# Compare `CLANCY_METRICS` runs

Offline comparator for the per-present CSVs the launcher's metrics toggle
writes (`logs\metrics-<stamp>.csv`, `CLANCY_METRICS`): median/P95/P99 frame
time, 1% low, fps, draws median (the scene thermometer), VRAM/RAM peaks,
page faults and, where present, the waitable swapchain's wait. Columns are
read by name, so a column added later does not break old comparisons.

    python metrics_ab.py metrics-a.csv metrics-b.csv
    python metrics_ab.py --ab metrics-ab.csv
    python metrics_ab.py --trim-seconds 10 --json out.json a.csv b.csv
    python -m unittest

Python 3.9+, standard library only. The first line of each file, the
warm-up (`--trim-seconds`, default 5) and rows under 500 draws (the world
off screen) are dropped and counted in the report; `--ab` also drops the
first second of each `CLANCY_AB` phase. A draws median more than 10% apart
warns that the scene/route is probably not the same.

It gives no verdict. Method: same route, frame generation and V-Sync off
for a native measurement, second run of each side counts; a gain is only
claimed from a measured A/B (median >= 0.5 ms or P95/1% low >= 2 ms
better, no artifact), otherwise the flag stays off.
