# BIGBIG V3.21 - evidence and scope

## User goals
Improve in-game texture/detail quality, stop delayed texture refinement and streaming stutter, and improve native gameplay frame pacing/FPS while preserving the existing single launcher and installation.

## Evidence
- Gameplay log `play.previous.log` records the dynamic descriptor ring at 131,072 used / 0 free / largest free run 0, with a large number of refused allocations and dropped draw work.
- The refusal path already attempts a bounded settle/reclaim/retry. The log shows no slots returned in the observed retry window.
- The descriptor allocator is shared by three materially different call paths: draw/table construction, root UAV tables, and the title-memory-by-address directory. The previous log did not identify which caller exhausted the ring.
- Texture event and mipmap drains were empty over repeated 1,000-submission windows. V3.21 now records title texture object create/map/unmap/write/evented/video-writeback/feed counts in the same window, so the next gameplay capture can distinguish missing ingress from a downstream upload/drain failure. The observed session had no queued first-copy/refill uploads, no mip groups, and no deferred work. This means the bottleneck is upstream of the drain in that capture, not evidence that increasing drain throughput would help.
- Existing DirectStorage logs show many successful landings with low typical wait/landing times; the sample does not establish storage as the primary cause of the persistent blurry appearance.

## Implemented in this worktree
- Dynamic descriptor allocation now captures the Rust caller location (`#[track_caller]`) and includes it in refusal and reclaim diagnostics. This identifies whether draw tables, root UAVs, or memory-directory setup are requesting the exhausted slots.
- The instrumentation does not alter allocation, reclamation, queue ordering, fences, or refusal behavior.
- A previously attempted host-list release edit was reverted because `HostList::release()` releases command allocator leases, not the dynamic descriptor ranges responsible for the observed ring saturation.

## Safety constraints
- Do not increase `SINGLES` or bypass the circuit breaker until the call-site and ownership evidence shows whether this is a leak or genuine in-flight demand.
- Do not force-release descriptors while submitted GPU work may still read them.
- Do not remove queue/fence waits or enable copy/async queues blindly.
- Do not claim visual quality or native FPS improvement without a corresponding in-game observation.

## Remaining release gates
1. Use the new refusal caller field to identify the dominant allocation path.
2. Trace that path's allocation-to-release lifecycle and add a regression test for the proven leak/retention defect.
3. Trace texture creation and content population independently from mip drains; determine whether the game sends texture fill/unmap events, whether host texture copies are created, and whether the mip registry receives valid payloads.
4. Fix the proven texture source/residency/view issue; preserve bounded upload and VRAM behavior.
5. Run tests, distribution build, verify V3.21 metadata in both binaries, review diff, then publish to the existing `origin/bigbig` branch.
6. Install in-place only after confirming the game is closed and backing up both existing executables. Keep `D:\canct\BigBig\BIGBIG.exe` as the only entry point.

## Release truth
V3.21 is not a visual-quality or 35-native-FPS success release until the actual game has been exercised in driving gameplay. Current code change is a diagnostic milestone, not a performance fix.