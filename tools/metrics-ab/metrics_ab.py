"""Compare `CLANCY_METRICS` CSVs (`metrics-<stamp>.csv`) side by side.

Offline and stdlib-only, like `tools/frame-report`: it reads the per-present
lines `crates/clancy-gpu/src/metrics.rs` writes, by column name (a column
added later neither breaks nor shifts the reading), and prints a Markdown
table plus, with `--json`, the same figures as JSON. It gives no verdict:
the numbers are shown, the decision stays human and recorded.

    python metrics_ab.py metrics-a.csv metrics-b.csv
    python metrics_ab.py --ab metrics-ab.csv      # one run, phases by `ab`
    python metrics_ab.py --trim-seconds 10 --json out.json a.csv b.csv

Method (the same the A/B rounds use): same route, frame generation and
V-Sync off for a native measurement, the second run of each side counts.
Rows are dropped, and counted in the report, when they are the file's
first line (its `frame_ms` counts from the process's start), inside the
warm-up trim, or under `--min-draws` draws (the world is not on screen;
`metrics.rs` marks 500+ as on screen). With `--ab`, the first second of
each phase is dropped too, as `ab.rs` does when it closes a phase.
"""

import argparse
import csv
import json
import math
import statistics
import sys
from pathlib import Path

REQUIRED = ("frame", "time_ms", "frame_ms", "draws")
OPTIONAL = ("ab", "vram_used_mb", "ram_working_set_mb", "page_faults", "waitable_wait_ms")


def percentile(sorted_values, pct):
    """`pct` (0..100) of an already sorted list, linear between neighbours."""
    if not sorted_values:
        raise ValueError("percentile of nothing")
    if len(sorted_values) == 1:
        return float(sorted_values[0])
    rank = (pct / 100.0) * (len(sorted_values) - 1)
    low = math.floor(rank)
    high = math.ceil(rank)
    if low == high:
        return float(sorted_values[int(rank)])
    frac = rank - low
    return sorted_values[low] * (1.0 - frac) + sorted_values[high] * frac


def _num(row, key):
    value = row.get(key)
    if value is None or value == "":
        return None
    try:
        number = float(value)
    except ValueError:
        return None
    # NaN/inf (a frame time the GPU timer could not measure) must not
    # poison the medians or the JSON: it reads as no number.
    return number if math.isfinite(number) else None


def read_rows(path):
    """The CSV's rows as dicts, checked by column name, not position."""
    with Path(path).open(newline="", encoding="utf-8-sig", errors="replace") as src:
        reader = csv.DictReader(src)
        names = reader.fieldnames or []
        missing = [c for c in REQUIRED if c not in names]
        if missing:
            raise ValueError(f"{path}: not a CLANCY_METRICS csv (missing {', '.join(missing)})")
        return [row for row in reader if row.get("frame_ms") not in (None, "")]


def groups(path, trim_seconds=5.0, trim_frames=0, min_draws=500, by_ab=False, ab_trim_seconds=1.0):
    """One file's kept rows, grouped: one group, or one per `ab` phase.

    Returns a list of `(label, rows, dropped)`; `dropped` counts every row
    a filter took out, so a comparison never hides what it threw away.
    """
    rows = read_rows(path)
    if by_ab and rows and "ab" not in rows[0]:
        raise ValueError(f"{path}: --ab needs the `ab` phase column, which this csv has not")
    stem = Path(path).stem
    kept = []
    dropped = 0
    dropped_by_phase = {}
    first_time = _num(rows[0], "time_ms") if rows else 0.0
    phase = None
    phase_since = None
    for index, row in enumerate(rows):
        time_ms = _num(row, "time_ms") or 0.0
        draws = _num(row, "draws") or 0.0
        frame_ms = _num(row, "frame_ms")
        ab = row.get("ab") if by_ab else None
        if by_ab and ab != phase:
            phase = ab
            phase_since = time_ms
        if (
            index == 0  # frame_ms counts from the process's start
            or frame_ms is None
            or frame_ms <= 0
            or index < trim_frames
            or (first_time is not None and time_ms - first_time < trim_seconds * 1000.0)
            or draws < min_draws
            or (by_ab and phase_since is not None and time_ms - phase_since < ab_trim_seconds * 1000.0)
        ):
            dropped += 1
            if by_ab:
                dropped_by_phase[ab] = dropped_by_phase.get(ab, 0) + 1
            continue
        kept.append(row)
    if not by_ab:
        return [(stem, kept, dropped)]
    by_phase = {}
    for row in kept:
        by_phase.setdefault(row.get("ab", "?"), []).append(row)
    # A phase the filters emptied stays in the list (its summarize then
    # refuses, naming it) instead of vanishing into a one-sided compare,
    # and each phase carries its own dropped count.
    phases = sorted(set(by_phase) | set(dropped_by_phase), key=lambda p: (len(p or ""), p or ""))
    return [(f"{stem} ab={phase}", by_phase.get(phase, []), dropped_by_phase.get(phase, 0))
            for phase in phases]


def summarize(label, rows, dropped=0):
    """One side's figures. Raises `ValueError` when nothing was kept."""
    if not rows:
        raise ValueError(
            f"{label}: no rows kept ({dropped} dropped by the first-line, "
            "warm-up and draws filters; a menu/loading run has draws under "
            "the threshold throughout -- try --min-draws 0 or a shorter "
            "--trim-seconds)"
        )
    frame_ms = sorted(_num(r, "frame_ms") for r in rows)
    total_ms = sum(frame_ms)
    worst = max(1, math.ceil(len(frame_ms) * 0.01))
    worst_mean = statistics.fmean(frame_ms[-worst:])
    draws = [v for v in (_num(r, "draws") for r in rows) if v is not None]
    result = {
        "label": label,
        "frames": len(rows),
        "dropped": dropped,
        "seconds": round(total_ms / 1000.0, 3),
        "fps": round(1000.0 / statistics.fmean(frame_ms), 2),
        "frame_ms_median": round(percentile(frame_ms, 50), 3),
        "frame_ms_p95": round(percentile(frame_ms, 95), 3),
        "frame_ms_p99": round(percentile(frame_ms, 99), 3),
        "low1_fps": round(1000.0 / worst_mean, 2),
        "frame_ms_max": round(frame_ms[-1], 3),
        "draws_median": round(statistics.median(draws), 1) if draws else 0.0,
    }
    for key, out in (("vram_used_mb", "vram_peak_mb"), ("ram_working_set_mb", "ram_peak_mb")):
        values = [v for v in (_num(r, key) for r in rows) if v]
        result[out] = round(max(values), 1) if values else None
    faults = [_num(r, "page_faults") for r in rows]
    result["page_faults"] = int(sum(v for v in faults if v is not None)) if any(v is not None for v in faults) else None
    waits = [v for v in (_num(r, "waitable_wait_ms") for r in rows) if v is not None]
    result["waitable_wait_ms_mean"] = round(statistics.fmean(waits), 3) if waits else None
    result["waitable_wait_ms_max"] = round(max(waits), 3) if waits else None
    return result


DELTA_KEYS = ("fps", "frame_ms_median", "frame_ms_p95", "frame_ms_p99", "low1_fps", "frame_ms_max", "draws_median")


def deltas(summaries):
    """Each side after the first against the first: absolute and percent."""
    if len(summaries) < 2:
        return []
    base = summaries[0]
    out = []
    for side in summaries[1:]:
        entry = {"label": side["label"], "against": base["label"]}
        for key in DELTA_KEYS:
            diff = side[key] - base[key]
            entry[key] = {
                "delta": round(diff, 3),
                "pct": round(100.0 * diff / base[key], 2) if base[key] else None,
            }
        out.append(entry)
    return out


def warnings(summaries):
    """Comparability warnings: the route is probably not the same."""
    out = []
    if len(summaries) >= 2:
        base = summaries[0]["draws_median"]
        for side in summaries[1:]:
            if base and abs(side["draws_median"] - base) > 0.10 * base:
                out.append(
                    f"draws median {side['label']}={side['draws_median']:.0f} vs "
                    f"{summaries[0]['label']}={base:.0f} (>10% apart): the scene/route "
                    "is probably not the same, so frame times are not comparable as-is"
                )
    for side in summaries:
        if side["frames"] < 600:
            out.append(f"{side['label']}: only {side['frames']} frames kept; a short sample swings P95/1% low")
    return out


def markdown(summaries, delta_rows, warn_rows):
    cols = [
        ("label", "side"), ("frames", "frames"), ("dropped", "dropped"), ("seconds", "s"),
        ("fps", "fps"), ("frame_ms_median", "median ms"), ("frame_ms_p95", "P95 ms"),
        ("frame_ms_p99", "P99 ms"), ("low1_fps", "1% low fps"), ("frame_ms_max", "max ms"),
        ("draws_median", "draws med"), ("vram_peak_mb", "VRAM peak MB"),
        ("ram_peak_mb", "RAM peak MB"), ("page_faults", "page faults"),
        ("waitable_wait_ms_mean", "waitable wait mean ms"),
    ]
    lines = [
        "| " + " | ".join(title for _, title in cols) + " |",
        "|" + "---|" * len(cols),
    ]
    for side in summaries:
        cells = []
        for key, _ in cols:
            value = side.get(key)
            cells.append("—" if value is None else (f"{value:.2f}" if isinstance(value, float) else str(value)))
        lines.append("| " + " | ".join(cells) + " |")
    for entry in delta_rows:
        lines.append("")
        lines.append(f"Delta {entry['label']} against {entry['against']} (no verdict: read the method note):")
        for key in DELTA_KEYS:
            d = entry[key]
            pct = "—" if d["pct"] is None else f"{d['pct']:+.2f}%"
            lines.append(f"- {key}: {d['delta']:+.3f} ({pct})")
    for warn in warn_rows:
        lines.append(f"\n> WARNING: {warn}")
    lines.append(
        "\nMethod: same route, frame generation and V-Sync off for a native "
        "measurement, second run of each side counts. A gain is only claimed "
        "from a measured A/B (median >= 0.5 ms or P95/1% low >= 2 ms better, "
        "no artifact); otherwise the flag stays off."
    )
    return "\n".join(lines) + "\n"


def compare(paths, trim_seconds=5.0, trim_frames=0, min_draws=500, by_ab=False):
    summaries = []
    for path in paths:
        for label, rows, dropped in groups(path, trim_seconds, trim_frames, min_draws, by_ab):
            summaries.append(summarize(label, rows, dropped))
    return summaries, deltas(summaries), warnings(summaries)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("csv", nargs="+", type=Path, help="metrics-<stamp>.csv files (2+ to compare)")
    parser.add_argument("--trim-seconds", type=float, default=5.0, help="warm-up dropped from each file (default 5)")
    parser.add_argument("--trim-frames", type=int, default=0, help="warm-up frames dropped from each file")
    parser.add_argument("--min-draws", type=float, default=500, help="rows under this many draws are off-screen (default 500)")
    parser.add_argument("--ab", action="store_true", help="group each file by its `ab` phase column")
    parser.add_argument("--json", type=Path, help="also write the figures as JSON here")
    args = parser.parse_args(argv)
    try:
        summaries, delta_rows, warn_rows = compare(
            args.csv, args.trim_seconds, args.trim_frames, args.min_draws, args.ab
        )
    except (ValueError, OSError) as exc:
        parser.error(str(exc))
    sys.stdout.write(markdown(summaries, delta_rows, warn_rows))
    if args.json:
        payload = {"sides": summaries, "deltas": delta_rows, "warnings": warn_rows}
        args.json.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
