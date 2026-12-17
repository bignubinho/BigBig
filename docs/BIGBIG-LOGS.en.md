# BIGBIG — summarized logs

[Português (Brasil)](BIGBIG-LOGS.md) · **English**

Numbers from real driving test sessions, summarized without personal data.
These are not lab A/Bs: scene, route and config change between sessions, and
each table states its caveat. Frame generation on does not count as native
fps; the fps below are native.

> **Current published release: V4.06** (the approved, frozen V4.05
> launcher is kept). Every section below is dated by the session's
> version: V2.11/V2.7 numbers are historical and do **not** describe
> V4.06. Do not compare different versions as if they were the same build.

## V4.03 session (16/12/2026 log, basis for V4.04)

- Once accepted, an upload lands within 1 frame; the wait is in the queue
  before the copy: the 12 MiB drain cap deferred 13,358 group events,
  1,097 of them visible on screen.
- Kept mips saturated at the 2,048 MiB cap; VRAM recorded at 11.6/13.7 GB
  of budget.
- The V4.04 fix is opt-in and off by default
  (`CLANCY_DRAIN_VISIBLE_EXTRA_MB`); no gain claimed without same-route
  A/B with frame generation off.

## V4.06 published (no new number claimed)

- A/B cells opt-in and **OFF by default** in the launcher: visible drain
  +12 MiB, mip-gap/census/drain-stats diagnostic counters, detile
  job-list+group and a shadow C++ heap kernel (K0); plus the honest
  DirectSlab counter. The V4.05 launcher is kept frozen.
- Clay-like textures are **not** fixed: the V4.03 session picture above
  stands (13,358 groups deferred in the pre-copy queue, 1,097 visible;
  kept saturated at ~2,048 MiB).
- Next measurement, in this order: counters-only baseline, then visible
  drain A/B, one factor at a time, same route, frame generation off,
  with Diego driving. Until then, no V4.06 fps/ms is claimed.

## V2.11 vs V2.7 (reference session)

V2.11 config: Series X, 2560×1440, FSR Ultra Quality, XeSS FG 2x, full
textures, default stream budget, upgrades 20, pedestrians 100%, traffic 75%.

| Metric (median of in-world windows) | V2.11 | V2.7 |
|---|---|---|
| native fps | **32.7** | 27.9 |
| ms/frame | **30.6** | 35.7 |
| frame median / P95 / P99 | **29.0 / 38.7 / 43.9 ms** | 33.9 / 45.1 / 55.0 ms |
| preparing | **3.9 ms** | 4.6 ms |
| draws/frame | 4,942 | 7,947 |
| GPU busy | 96% | 91% |
| VRAM | ~9.7 GB | ~10.1 GB |

**Central caveat:** draws fell 38% (lighter scene + traffic at 75%). In the
comparable heavy stretch (7,296 draws): **29.3 fps, P95 42.3 ms** — a real
gain of ~+1.4 fps and −2.8 ms P95, not the +4.8 fps of the overall median.
The preparing tail in the heavy stretch did not disappear.

## GPU detile: the clear wide-detile gain

| | V2.11 (wide) | V2.7 |
|---|---|---|
| mips prepared on GPU | **11.28%** (88,647/786,000) | 3.52% |
| prepared per second | ~180/s | ~122/s |
| no-scratch refusals | **354** (83.8 MiB) | 3,619 (1,241.9 MiB) |

Remaining refusals: tail 73.2% and small 15.3% of attempts. Tail is the next
stage's target; small already fell a lot in bytes.

## Drain, queue, admission

- Budgeted drain (2 ms) + 4 MB cap + priority: median take+drain of
  28 µs/submission, queue practically zero.
- Make-ahead working: the early thread built 126,950 textures against
  67,274 from the drain in the session.
- Admission: pool peak 3,257 MB of 6,236 MB, **zero refusals**. Pool and
  VRAM are not the ceiling.
- Zlib store active, but with no hit counter in the log: gain not measurable
  in that session. Instrumentation missing — recorded, not invented.

## Stutter

- V2.7: P95 45.1 ms / P99 55.0 ms, preparing tail up to 9.5 ms — repeated
  wide-tail stutter, not an isolated hitch.
- V2.11: 73 long frames in the session (median 84 ms; extremes are
  transitions), "sending textures" still the largest named slice. Textures
  remain the tail, even with a budgeted drain.

## Earlier milestones

- **Thin lists (V2.1)**: +4–5 fps while driving, screenshot at 29 native fps
  with FG 57. Textures still awful back then — fps and textures are separate
  fronts.
- **Pool native (V2.3)**: 2.65 GB used of 6,236 MB, zero refusals. The
  pool-as-ceiling hypothesis died with proof.
- **V2.0 resident pipelines**: 17.4 GB private commit, VRAM up to 11 GB,
  18–21 fps while driving. Fixed in V2.1 (disk without residency).
- **Official 1.8.3 reference**: in-world typically 25–27 native fps,
  preparing 1.8–4.0 ms, GPU 78–91%, VRAM 8.6–9.9 GB. Bottleneck: title CPU
  recording thousands of draws + already-high GPU; not cache or heap.
- **Goal**: 35 fps = 28.6 ms/frame. From the historical V2.11 heavy
  stretch (29.3 fps), ~5 ms of wall time remained — no single piece
  does that; a dated benchmark, not the V4.06 number.
