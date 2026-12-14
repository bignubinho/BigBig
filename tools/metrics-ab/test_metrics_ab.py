import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import metrics_ab

HEADER = "frame,time_ms,frame_ms,draws,ram_commit_mb,ram_working_set_mb,vram_used_mb,vram_budget_mb,shared_used_mb,ab,page_faults"


def csv_text(rows, header=HEADER):
    lines = [header]
    for i, (frame_ms, draws, ab) in enumerate(rows):
        lines.append(f"{i},{i * 10:.3f},{frame_ms},{draws},100,200,3000,16000,10,{ab},2")
    return "\n".join(lines) + "\n"


class MetricsAbTests(unittest.TestCase):
    def write(self, folder, name, text):
        path = Path(folder) / name
        path.write_text(text, encoding="utf-8")
        return path

    def test_percentile_and_low1(self):
        values = sorted(float(v) for v in range(1, 101))
        self.assertEqual(metrics_ab.percentile(values, 50), 50.5)
        self.assertAlmostEqual(metrics_ab.percentile(values, 95), 95.05)
        rows = [{"frame_ms": str(v), "draws": "1000"} for v in values]
        side = metrics_ab.summarize("x", rows)
        self.assertEqual(side["low1_fps"], 10.0)  # worst 1% is the 100 ms frame
        self.assertEqual(side["frame_ms_max"], 100.0)

    def test_filters_first_warmup_and_offscreen(self):
        with tempfile.TemporaryDirectory() as folder:
            # time_ms steps 10 ms: trim 0.05 s drops the first 5 rows, the
            # first row anyway, and draws<500 rows wherever they are.
            rows = [(999, 1000, 0)] + [(10, 1000, 0)] * 10 + [(10, 100, 0)] + [(20, 1000, 0)] * 10
            path = self.write(folder, "metrics-a.csv", csv_text(rows))
            summaries, _, _ = metrics_ab.compare([path], trim_seconds=0.05)
            side = summaries[0]
            self.assertEqual(side["frames"], 16)
            self.assertEqual(side["dropped"], 6)
            self.assertEqual(side["frame_ms_median"], 20.0)
            self.assertEqual(side["vram_peak_mb"], 3000.0)
            self.assertEqual(side["page_faults"], 32)

    def test_columns_read_by_name_not_position(self):
        header = "draws,frame_ms,time_ms,frame,extra_new_column"
        text = header + "\n1000,10,0,0,x\n1000,10,10,1,x\n1000,20,20,2,x\n1000,20,30,3,x\n"
        with tempfile.TemporaryDirectory() as folder:
            path = self.write(folder, "metrics-a.csv", text)
            summaries, _, _ = metrics_ab.compare([path], trim_seconds=0)
            self.assertEqual(summaries[0]["frames"], 3)
            self.assertIsNone(summaries[0]["vram_peak_mb"])

    def test_missing_required_column_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            path = self.write(folder, "metrics-a.csv", "frame,frame_ms\n0,10\n")
            with self.assertRaisesRegex(ValueError, "missing"):
                metrics_ab.compare([path], trim_seconds=0)

    def test_ab_phases_grouped_and_phase_warmup_dropped(self):
        with tempfile.TemporaryDirectory() as folder:
            rows = [(10, 1000, 0)] * 200 + [(20, 1000, 1)] * 200
            path = self.write(folder, "metrics-ab.csv", csv_text(rows))
            summaries, delta_rows, _ = metrics_ab.compare([path], trim_seconds=0, by_ab=True)
            self.assertEqual([s["label"] for s in summaries], ["metrics-ab ab=0", "metrics-ab ab=1"])
            # The first second of each phase (100 rows at 10 ms steps in
            # time_ms, the file's first row among phase 0's) is gone.
            self.assertEqual(summaries[0]["frames"], 100)
            self.assertEqual(summaries[1]["frames"], 100)
            self.assertEqual(delta_rows[0]["frame_ms_median"]["delta"], 10.0)

    def test_delta_and_draws_warning(self):
        with tempfile.TemporaryDirectory() as folder:
            a = self.write(folder, "metrics-a.csv", csv_text([(10, 1000, 0)] * 50))
            b = self.write(folder, "metrics-b.csv", csv_text([(12, 2000, 0)] * 50))
            summaries, delta_rows, warn_rows = metrics_ab.compare([a, b], trim_seconds=0)
            self.assertEqual(delta_rows[0]["frame_ms_median"], {"delta": 2.0, "pct": 20.0})
            self.assertTrue(any("not the same" in w for w in warn_rows))
            text = metrics_ab.markdown(summaries, delta_rows, warn_rows)
            self.assertIn("no verdict", text)
            self.assertIn("WARNING", text)

    def test_trim_frames_drops_exactly_that_many(self):
        with tempfile.TemporaryDirectory() as folder:
            path = self.write(folder, "metrics-a.csv", csv_text([(10, 1000, 0)] * 10))
            side = metrics_ab.compare([path], trim_seconds=0, trim_frames=3)[0][0]
            self.assertEqual((side["frames"], side["dropped"]), (7, 3))

    def test_non_finite_and_invalid_numbers_do_not_poison(self):
        with tempfile.TemporaryDirectory() as folder:
            rows = [(10, 1000, 0)] * 5 + [("NaN", 1000, 0), (10, "NaN", 0), ("inf", 1000, 0)] + [(10, 1000, 0)] * 5
            path = self.write(folder, "metrics-a.csv", csv_text(rows))
            side = metrics_ab.compare([path], trim_seconds=0)[0][0]
            self.assertEqual(side["frame_ms_median"], 10.0)
            self.assertEqual(side["draws_median"], 1000.0)
            json.dumps(side)  # no NaN leaking into the JSON
            bad = self.write(folder, "metrics-b.csv", csv_text([(10, "x", 0)] * 10))
            side = metrics_ab.compare([bad], trim_seconds=0, min_draws=0)[0][0]
            self.assertEqual(side["draws_median"], 0.0)

    def test_ab_without_the_column_or_with_an_empty_phase_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            no_ab = self.write(folder, "metrics-a.csv",
                               "frame,time_ms,frame_ms,draws\n" + "".join(f"{i},{i * 1000},10,1000\n" for i in range(10)))
            with self.assertRaisesRegex(ValueError, "ab"):
                metrics_ab.compare([no_ab], trim_seconds=0, by_ab=True)
            rows = [(10, 1000, 0)] * 200 + [(20, 100, 1)] * 200  # phase 1 off screen throughout
            gone = self.write(folder, "metrics-ab.csv", csv_text(rows))
            with self.assertRaisesRegex(ValueError, "ab=1"):
                metrics_ab.compare([gone], trim_seconds=0, by_ab=True)

    def test_ab_dropped_counts_are_per_phase(self):
        with tempfile.TemporaryDirectory() as folder:
            rows = [(10, 1000, 0)] * 200 + [(20, 1000, 1)] * 200
            path = self.write(folder, "metrics-ab.csv", csv_text(rows))
            summaries = metrics_ab.compare([path], trim_seconds=0, by_ab=True)[0]
            self.assertEqual([(s["frames"], s["dropped"]) for s in summaries], [(100, 100), (100, 100)])

    def test_cli_writes_json(self):
        with tempfile.TemporaryDirectory() as folder:
            a = self.write(folder, "metrics-a.csv", csv_text([(10, 1000, 0)] * 50))
            b = self.write(folder, "metrics-b.csv", csv_text([(9, 1000, 0)] * 50))
            out = Path(folder) / "out.json"
            run = subprocess.run(
                [sys.executable, str(Path(__file__).with_name("metrics_ab.py")),
                 "--trim-seconds", "0", "--json", str(out), str(a), str(b)],
                capture_output=True, text=True, check=True,
            )
            self.assertIn("median ms", run.stdout)
            payload = json.loads(out.read_text(encoding="utf-8"))
            self.assertEqual(len(payload["sides"]), 2)
            self.assertEqual(payload["deltas"][0]["frame_ms_median"]["delta"], -1.0)


if __name__ == "__main__":
    unittest.main()
