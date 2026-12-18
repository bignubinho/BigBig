# BIGBIG — changelog

[Português (Brasil)](CHANGELOG.md) · **English**

Own versioning: a normal deploy bumps the minor (V2.1, V2.2, ...); a large
change bumps the major. **V3 only when car, terrain and pedestrian textures
are fixed in a driving test**, without losing fps. Full rule in
[docs/bigbig-versioning.md](docs/bigbig-versioning.md).

Base: official Clancy v1.8.3, forked side by side, upstream kept intact as
rollback. Measurement hardware: RX 9070 16 GB + Ryzen 5 5600 + 32 GB
DDR4-3200, 2560×1440. Goal: everything on full, 35 native fps, no ugly
picture.

## V4.40 - preparing-fine bind/descriptor judge (P0-3)

- **Counters only, off for playing**: a new cell, Measure
  bind/descriptor (`draw_times`, OFF), alone in its
  measurement session -- never with the diagnostic counters
  (rdtsc a bind would contaminate `submit_split`), Fast
  heap, Draw packets or the lock census. A new `draw times
  v1` line per frame: tables, entries looked at / made
  (buffer views among them), descriptor-heap lock waits,
  readable asks and list binds (tables, dropped), with ms a
  span. Spans are nested and say so (`nested=declared`):
  the outer span is the mass, the inner ones only name the
  owner, never sum them as disjoint. No binds in the window
  says `na`, never a measured zero.
- **No new behaviour, no gain claimed**: off, no clock is
  read (one flag load a site) and the playing path is bit
  for bit; on, it only counts, and the ms read as a ceiling
  (timing perturbs preparing). This is the new core's P0-3
  judge: bind/descriptor only joins the queue with mass
  above the pre-registered threshold in the dense stretch,
  in a separate session, same warmed route, frame
  generation off to measure, one factor at a time. No
  enforce, no HLSL/C++ (the span is host CPU). Impact: NOT
  QUANTIFIABLE WITHOUT A BENCHMARK.

## V4.39 - complete TLAS judge and kept time-at-ceiling (P0-2)

- **Counters only, off for playing**: two existing cells, OFF,
  in separate sessions, never both together.
  `tlas_reuse_stats` gains the `tlas build v1` line:
  build/update/refit by class (top/bottom/rehydrate; a TLAS
  refit no longer disappears inside the tops),
  instances/geometries, destination/scratch bytes, and the host
  CPU that recorded the batch, apart from the loop that records
  the builds. The window is the minute, said in the line
  (`window=minute`): it is not ms/frame.
- `queue_ram_stats` gains kept-mips time-at-ceiling on the
  `queue ram v1` line: percent of sampled time at >=95% and
  >=100% of the limit, raw buckets, longest episode, and `gap`
  (no fresh sample) and no-limit kept apart, never counted as
  headroom. With no sample it says `na`, never a measured zero.
- **No new behaviour, no gain claimed**: off, no clock is read
  and the integrator is not even called; on, it only counts.
  This is the new core's P0-2 judge: TLAS reuse/refit and kept
  policy only join the queue with mass above the pre-registered
  threshold, in a separate session, same warmed route, frame
  generation off to measure, one factor at a time. Impact: NOT
  QUANTIFIABLE WITHOUT A BENCHMARK.

## V4.38 - submission-lock judge and a completed submit census

- **Counters only, off for playing**: the existing Count
  passes and submissions cell (`pass_submit_census`, OFF for
  playing, a declared diagnostic) now measures submission
  lock wait and hold by caller (late title, own/FG, sync,
  settle and try-lock), with hold counted until the guard
  drops in the caller - the join after submit is inside the
  number, not undercounted. New `lock census v1` line with
  mean, max and bucket tails; an aggregated window has no
  honest P95 and the line does not claim one.
- **Submit census closed in the host**: the sites that were
  declared but never counted (pre-send single, title groups,
  card dirty/copies) and the `send_lists` tail now count;
  the line gains `exec_total_host`, `lists_per_exec`,
  `coalesced_saved` and `coalesce_ratio` (`n/a` with no
  flush, never a measured zero). Copy-run census fixed: it
  double-counted on the barrier path and did not count on
  the fallback. Executes owned by other modules (detile,
  DLSS, RT) stay outside the total and the name says so.
- **No new behaviour, no gain claimed**: off, no clock is
  read; on, it only counts. This is the new core's P0-1
  judge: lock and coalesce mass only decides a redesign
  after a separate session, same warmed route, frame
  generation off to measure, one factor at a time. Impact:
  NOT QUANTIFIABLE WITHOUT A BENCHMARK.
- **Standard executables are back**: the standard build
  replaces the x86-64-v3 one installed for the A/B. The v3
  build was not promoted: the sandwich stayed incomplete
  and contaminated (frame generation on, different
  route/duration, a GPU crash on the standard leg and
  different crash-guard/DRED/slab on the v3 leg) and did
  not meet the pre-registered threshold in the dense cut.

## V4.37 - FSR Balanced in the playable preset

- **Playable weekend card corrected**: FSR Performance was
  rejected in visual testing (too ugly to play), so the preset
  uses **FSR Balanced (~58% per axis)** as the acceptable visual
  floor. Full texture, 50/50 density, ray tracing at its full
  minimum (not RT off), XeSS 2x for playing, readers 4/4,
  streaming log on and diagnostics off stay. Named diff, backup
  and exact Undo stay. No FPS promise: gains only in A/B on the
  same warmed route, frame generation off to measure, one factor
  at a time.

## V4.36 - playable weekend and separate v3 build

- **Playable weekend card** (the old Performance, same id): the
  full light combo for playing in one click, with the diff named
  first and an exact Undo. FSR Performance (~50% per axis,
  lighter picture), full texture, vsync off, ray tracing at its
  full minimum (not RT off), half the crowd and traffic, readers
  4/4, XeSS 2x for playing, streaming log on and the count-only
  diagnostics off (draw packets and fast heap). No FPS promise:
  frame generation presents frames, it does not raise the base.
  Another card returns picture, density and RT; XeSS, the log
  and the readers stay, and Undo restores the exact previous ini.
- **Separate, marked x86-64-v3 build**: the same code compiled
  with `target-cpu=x86-64-v3` + fat LTO ships as
  `BIGBIG-V4.36-x86-64-v3.zip`, an option for AVX2 (x86-64-v3)
  CPUs, never the default. The normal `BIGBIG-V4.36.zip` stays
  the compatible one and is the only zip the updater installs
  (exact name preferred, even with the v3 asset listed first).
  No PGO bundled and no gain claimed: v3 only becomes default,
  if ever, after a same-route A/B without frame generation, one
  factor at a time.
- Card texts in all 11 languages; no new preset touches output
  resolution, `extra`, folders or saves.

## V4.35 - mush judges, packet census and last session

- **Streaming log switch + title pressure**: the existing
  `CLANCY_STREAM_LOG` becomes an Advanced switch (on on the
  install, switchable off) and its minute line now samples,
  in release, the title's own stream state: starved frames,
  pressure frames and the reserve. Read-only, nothing in the
  game changes. Stage 0 of the stream-pool-calm question:
  first measure whether pressure stays high after the peak,
  only then think about calming it.
- **Draw packet census (count only)**: new Off|Count only
  picker, off for playing (diagnostic). Counts how many
  identical consecutive draws could join into one packet,
  with break reasons, a histogram and `unknown` required to
  stay 0. No new ExecuteIndirect, no enforce: a hand-edited
  `on` coerces to count-only and logs it. Its own measurement
  session, alone, never stacked with Fast heap.
- **Last session card on Play** (idea of the Bogdy Launcher
  2.1.0, reimplemented; see NOTICE): collapsed, base FPS in
  the title, 1% low, p95 and the recorded settings. Frame
  generation is named as a mode, never multiplied in. The
  comparison with the previous session shows only when no
  recorded setting diverged; diverged, it names what changed
  and does not compare. A free session, not a benchmark. The
  x hides that session, the Advanced switch hides the card,
  and the go-back button reuses the existing rollback. The
  `session.txt` sibling is now also written with the card on,
  even without the session report.
- **Mush/flicker A/B pack documented, no blind default**:
  identical counters on both sides (antiflash,
  time-to-visible, detile bytes, diag, stream log), one
  factor at a time, in the order XeSS off, vsync on, FSR
  Quality, mip_bias off, texture_upgrades, night barrier
  off, barrier_batch off, rt_reduced off, governor last. No
  new default was switched on by guessing.
- Deliberately out of this version: Fast heap enforce, a new
  ExecuteIndirect, a faked RT off, a preventive Jaxe.7 port
  and the x86-64-v3 build (still isolated, not promoted).
- No FPS gain declared: counters and reading. FPS is decided
  by the same warm route, frame generation off, Diego
  driving and saying "terminei".

## V4.34 - fine tuning: honest screen, single minidump, lighter window

- **Honest frame generation without the suite**: inspector, bar
  and cover showed "XeSS 6x (AMD-NR)" even with the suite not
  downloaded, when the game starts at native XeSS 2x. They now
  show what will run, with "suite not downloaded" beside it.
- **Single minidump**: the Fixes switch only changed the ini and
  never armed/disarmed Windows; Fixes and Advanced now render
  the same card, with the switch rolling back if Windows refuses.
- **Lighter window**: the ready state (inspector/bar/cover), the
  Graphics warnings that read settings.ini whole and the monitor
  list no longer touch disk every frame (2 s cache; PLAY and
  Prepare read fresh). No behavior change.
- **Pacing and governor named**: the paused-pacing warning under
  XeSS now uses the environment's own criterion (a suite 5x/6x
  multiplier does not pause pacing), and the governor-in-shadow
  warning also shows beside its Advanced switch, in 11 languages.
- **Conflicts named**: pipeline 1+4 both on (4 wins) and the zlib
  store forcing a 32 GB cache over the picker get an Advanced
  banner, in 11 languages. Same precedence, nothing silent.
- **prompts_version checked**: it was already in the defaults (as
  a constant); a regression test locks Xbox surviving restarts.
- No FPS gain declared: a launcher tune-up, no engine change.
  FPS is decided by the same warm route, frame generation off,
  Diego driving and saying "terminei".

## V4.33 - V4.32 regression fix: readers back to 4/4, combo FSR and DRED out of playing

- **Readers back to 4/4 on the Performance card**: V4.32 put
  DirectStorage 12 and helpers 6 in the combo and Diego's car
  session regressed (dense 22.12 FPS/45.18 ms against 26.10/38.30
  in the comparable V4.31 session; preparing and heap rising, GPU
  waiting on CPU). The card returns to 4/4; 12/6 stay a manual
  Advanced picker option for A/B, not the default. Not a frozen
  A/B: single culprit unproven, rollback is the named bet.
- **Combo FSR persisted**: the Performance card writes FSR
  Performance and deploy leaves the effective config that way
  (the V4.32 session ran FSR Quality, a combo divergence).
  Picture-first players return via the Balanced card or the
  picker; the card ACTIVE seal disarms if the value changes.
- **DRED out of the playing baseline**: new Advanced switch, off.
  On only for a card-failure diagnostic session; off keeps the
  after-crash automatic diagnostic. The manual
  `CLANCY_D3D12_DRED=1` leaves extra on deploy.
- **Kept**: complete RT minimum (not off), `ds_priority` on and
  switchable for A/B, heap delta count-only off for playing.
- **x86-64-v3 + fat LTO build**: evaluated as an isolated A/B,
  never mixed with this rollback in one gain claim. Not a public
  default without a minimum requirement or two builds (old CPUs
  without AVX2 cannot run it). Impact without benchmark: not
  quantifiable.
- No FPS gain declared: the same warm route, frame generation
  off, Diego driving and saying "terminei" decides.

## V4.32 - effective config for real, complete RT minimum and count-only heap

- **The Performance card is now the whole combo**: on top of
  the V4.31 light combo, applying the card sets the readers to
  12/6 (DirectStorage 12, translator helpers 6) and the
  complete RT minimum. Before, the card left the readers at
  4/4 and the session ran a different configuration than
  promised. The apply dialog shows every key; going back is
  another card or Undo (readers stay, adjust in the Advanced
  pickers).
- **Complete RT minimum, without pretending it is off**: the
  switch now also lowers ray-traced shadows, the structure
  (BVH) and the mirror to the floor, with ambient light,
  reflection and light shadows. There is no fully-off ray
  tracing in this title -- its scale has no "off" -- and the
  name says so. Turning it back up stays one click.
- **Disk reads do not wait behind the game**: new Advanced
  switch, on. The readers already ran at normal priority since
  V3.6 (the Clancy 1.9.9 piece, audited: already equivalent
  here); now the real value shows in the launcher and off
  restores the old queue for A/B.
- **Fast heap (test, count only)**: own technology in shadow --
  it only counts in the log what changes each frame and how
  many copies could be skipped or reused, without changing the
  picture. Off for playing (diagnostics cost a little); set
  Count only for the measurement session.
- **Neural duplication fixed at the root**: six neural keys
  were written twice into launcher.ini on every save; the list
  carried the block twice. Fixed, with a test that locks any
  repeated key out.
- No FPS gain declared: the driving test on the same route
  decides, frame generation off to measure native. A generated
  frame (XeSS 2x/3x) is not native FPS.

## V4.31 - clean cover, light Performance combo and readers up to 12

- **Clean cover**: hero with one status line, compact image
  cards with a "Recommended" seal by card memory, and the rest
  (game folder, profiles, prepare shaders, status) under "More
  options", which opens by itself when something is missing to
  play. No function was removed; applying still shows the diff,
  with backup and Undo.
- **Performance is now the light combo** (the configuration
  that made Bogdy feel better, no engine magic): FSR
  Performance, full texture, vsync off, reduced ray tracing on,
  quality groups and ultra off, and half the crowd and traffic.
  The apply dialog shows every key that changes; going back is
  one click on another card (full density back, reduced RT off)
  or Undo, which restores the exact choices. No card turns on
  an engine cell.
- **File readers (DirectStorage) up to 12** and **translator
  helpers fixed at 6** in the Advanced pickers, off by default
  as before. The value that ran already goes to the log
  (`dstorage: workers started`); a manual `extra` value keeps
  the last word, and the cell beating the preset is named on
  the page.
- Out, named: direct heap in mapped VRAM and the VRAM guard
  enforce are large work and stay for the next version, with
  plan and proof defined; a main thread with its own core did
  not go in (current placement has no such mode and wrong
  affinity makes it worse). No FPS gain declared: the driving
  test on the same area decides, frame generation off to
  measure native.

## V4.29 - new Jaxe-style launcher, Frame Warp and Dynamic MFG

- **Launcher rebuilt (Jaxe replica, BIGBIG colours)**: side menu
  with search and 13 areas (Play, Graphics, Detail, Frame
  generation, Neural (AMD), Frame Warp, Controls, Mods, System,
  Tools, News, Fixes and Advanced), a right panel that is always
  visible with a summary of what will run, and a bottom bar with
  a single PLAY button. Idea and layout from Jaxe (GPL-3.0), our
  own code; credit in NOTICE, no Jaxe code or binary copied.
- **Frame generation in one picker**: off, FSR 2x, MVFG
  2x/3x/4x, DLSS by card, XeSS 2x, XeSS 3x/4x (OptiScaler),
  XeSS 5x/6x (AMD-NR) and FSR 2x through the suite, each suite
  entry with a "suite downloaded" or "suite not downloaded"
  chip. The summary shows the effective generation: XeSS 6x
  reads as 6x, not 2x.
- **Neural (AMD) cleaned up**: clear chips for what is already
  downloaded and what is missing (suite, Mochi, XeSS, author
  program, weights, helper) and one main button that says the
  next step.
- **Native Frame Warp**: shows the camera turn a little early,
  so turning feels like it answers faster. It is not FPS: it is
  turn latency. Controls in the launcher Frame Warp area and
  live in F10 (F9 stays the same). With frame generation it can
  pause, per the "use with frame generation" option; with
  Streamline generation it pauses and F9 says why.
- **Dynamic MFG**: the suite adjusts the multiplier by itself to
  try to hold an FPS target (automatic or 60 to 240), generated
  frames included. It only works with the suite XeSS; without
  the suite downloaded it does nothing.
- **Out, named**: Jaxe ANR did not come in (another external
  route, no tested base here); Neural does not go into F10 (it
  is set in the launcher and applies at the next start); Frame
  Warp with Streamline generation pauses instead of pretending
  to turn.
- No FPS gain declared: the new layout and Frame Warp need the
  driving test on the same area.

## V4.30 - less stutter and visual fixes (Bogdy 2.6.0 ideas)

- **Lit windows at night without flicker (AMD only)**: after
  working out which windows are lit, the game now waits for
  that work before drawing the light -- against night window
  and building-light flicker. Switch on the Advanced page
  ("Lit windows at night without flicker (AMD)"), on and
  switchable off; on a non-AMD card it does nothing. The log
  counts how often the work ran and how many waits were
  recorded (`night barrier v1`), so the night test can compare
  on and off in the same area. A hypothesis under test, not a
  proven fix, and no FPS gain is claimed.
- **Keeping textures by use is a switch now**: a kept texture
  never reused leaves memory first and one already reused
  stays protected -- it was already on, hidden in the manual
  setting; now it is the "Keep textures by use" switch on the
  Advanced page, on and switchable off, with no second source
  giving orders.
- **The post-failure guard also holds free-space reuse off**:
  in the 3 guarded starts after the card or its driver stops,
  copy free-space reuse stays off too, beside the risky
  switches it already held.
- **An entry with no entity no longer crashes**: an instance
  list entry with entity 0 could make the game read an invalid
  address while building the unheld-object warning; now it is
  counted in the log (beside skipped entries with an unheld
  object, without spam) and never read.
- **XeSS gets no sharpening, and now it says so**: F10 and the
  launcher say upscaler sharpening applies to FSR and DLSS
  only; with XeSS it is not applied.
- **Card-memory-in-use warning**: if another program holds
  over 1 GB of card memory, Home names it and how much (and
  the preflight records it). Warning only, Play is not
  blocked; switch on the Advanced page, on and switchable off.
- Ideas credited to Bogdy 2.6.0 in NOTICE; no Bogdy code was
  read or copied, everything reimplemented in our own code.

## V4.28 - protection after the graphics card stops

- **Post-failure guard (Bogdy 2.6.0 idea, our own code)**: after
  the graphics card or its driver stops (the crash log the
  launcher already reads), the next 3 starts keep the risky
  switches off — group detile, async compute, dynamic chunks,
  heavy GPU timing, native F16 and the no-hits test — even if
  the manual setting turns them on. Picture quality, textures
  and frame generation are not lowered in secret. Switch on the
  Advanced page ("Protection after the graphics card stops"),
  on in this install and switchable off; turning it off cancels
  at once. Advanced shows how many guarded starts are left, the
  settings banner names every switch held down, and the session
  report records the guard. An old, already-seen crash never
  re-arms it. No FPS gain claimed: this is protection against
  repeating the failure, not speed. Idea credited to Bogdy in
  NOTICE; no Bogdy 2.6.0 code was read or copied.

## V4.27 - Jaxe parity: neural fixed and the AMD tab separated

- **External neural fixed**: the network scale now goes as a
  fraction (1.0/0.85/0.67); before it went as 100/85/67 and the
  network worked at an absurd scale. The suite helper now also
  copies the folders that were missing (`dlssnr-amd`, `FSR4Fast`,
  companions), incrementally (only what changed; the first time can
  copy about 1 GB), with a manifest and rollback on failure,
  preserving the generated weights. Turning it off removes only
  what is ours and unchanged.
- **Honest multiplier**: 3x-6x is asked uncapped only when the
  helper is really staged beside the game; without it, it falls
  back to 2x and the log says the multiplier that ran. F9 shows
  the AMD NEURAL line (for example `MOCHI X4`) as active only if
  the helper really loaded in the process.
- **AMD tab separated**: status per package (suite, Mochi, XeSS,
  author's program, weights, helper), download/check per package,
  open the folder, weights step by step and a button to open the
  author's program -- only at your click, with the hash checked
  again; BIGBIG never opens it by itself. Runtime (Off/Auto/
  Mochi), multiplier 2x-6x and FSR 2x synced with the main picker,
  preset and custom passes/scale are separate controls: generated
  frames without the neural picture and the reverse both work.
  Missing weights now warn on the tab and at start.
- **Anti-Lag 2 paired with FSR**: it stays on with FSR 2x
  generation and pauses only for the other generators. FSR pacing
  picker (Auto/AMD driver/Own) on the AMD tab. Even pacing warns
  that it pauses under XeSS generation.
- **Detail in Graphics**: detail distance (LOD) and post effects
  through the game's real keys (the game's own value writes
  nothing), and high shadows/RT/reflection+GI moved from Advanced
  here, same keys, not duplicated, no hidden quality drop.
- **Fixes, changelog and guide**: a Fixes page under Support
  grouping the fixes that already existed with real switches, the
  changelog inside the launcher, a searchable switch guide and
  export/import settings (with a backup on import). The
  recommendation now writes its reasons.
- Native AMD Frame Warp, Dynamic MFG, ANR, automatic tuning,
  shared cache and themes stay out, named, with no dead button:
  AMD warp is engine work (only the NVIDIA Reflex warp exists,
  needing your own file), and the rest are third-party
  alpha/licence without a safe backend in this version. No FPS
  gain is declared: a generated frame is not native FPS and the
  measurement is the same route, no generation, driving.

## V4.26 - AMD tab and external neural (AMDNR suite, downloaded from its author)

- New **AMD** tab between Graphics and Controls (Ctrl+9): the AMD
  controls in one place, with the same keys as always (nothing
  changes in `launcher.ini` or profiles). Moved into it: sharper
  ground/signs from afar (16x), AMD distant textures, headlamp
  without the broken sparkle, frames generated by the AMD card
  (FSR) and reduced ray tracing. On a non-AMD card the tab shows
  a notice and disables the controls, without disappearing.
- **Anti-Lag 2** is now a switch on the AMD tab: written to the
  game file at every start (the same store F10 edits, one truth)
  and hidden from the Game options page so there are not two
  screens for it. It turns itself off while frame generation runs.
- **External neural**: integration with the **AMDNR by 3zwr1**
  suite (built on OptiScaler), which **is not in the BIGBIG
  package** and is not distributed by it. The button on the AMD
  tab downloads the author's three official files (suite, Mochi
  component and the author's program, kept without running it),
  checked by SHA-256, into the `amdnr` folder. Nothing downloads
  by itself or when pressing Play.
- With the switch on, at every start the launcher stages the
  suite's helper beside the game (`winmm.dll` + `OptiScaler.ini`
  generated from the suite's template, with a manifest and
  SHA-256 per file) and asks for the chosen multiplier (3x to 6x)
  and quality preset (3/2/1 passes). Turning off removes only
  what is unchanged; a foreign file in the way or the Mods page's
  OptiScaler installed refuses without overwriting, says so, and
  the game opens without the helper. A failure midway undoes
  what was placed.
- Honest: a generated frame **is not native FPS** (a 20 FPS base
  at 4x shows ~80 frames, only 20 real, with possible blur and
  lag), each neural pass costs GPU time, your antivirus may ask
  about the helper, and the **network weights are not included**:
  they are generated on your PC by the author's program from
  your own `nvngx_dlssnr.dll`, which BIGBIG does not provide. The
  game log says the multiplier that really ran. No preset turns
  any of this on and no FPS gain is claimed without the driving
  test on the same dense area.

## V4.25 - Jaxe audit: cheap cuts and counters before touching behaviour

- Repeated notices without needless checking: the
  repeated texture-notice check runs only when
  someone uses the count, and the fast way instead of
  comparing all against all. The picture is unchanged.
- Remembered route without scanning it all: when the
  route list fills, who leaves is picked from a slice
  of it (it scanned 8,192 names under lock, millions
  of comparisons a minute), and what is used again
  stays longer. The picture is unchanged.
- Bigger kept texture measure: the cache already
  existed (32 per helper); now it keeps 128 and counts
  hits in the log. No duplicating what was there.
- Reserve before copying to the cache: the same
  BCPack request at the same time does not copy its
  decoded data to the disk cache again; avoided
  duplicates counted in the log. BCPack only.
- Three diagnostic counters (off for playing, on in
  the measurement profile): empty lists at submit,
  FSR notices per frame and the reflection table
  repeated in one batch. Counting only; skipping,
  grouping or reusing waits for the number.
- Out, with reason: embedded OptiScaler/MFGUnlocker/
  AMD-NR (Intel licence and redistribution) and Frame
  Warp in this version (visual risk). No third-party
  executable downloaded. No fps gain declared without
  the test in the same dense area.

## V4.24 - downtown: heap batch, dropped reasons and join waits

- Why downtown falls to 16-17 fps: the card waits
  (GPU 65% busy), the CPU preparing the frame is the
  limit. The Mandy jump is a lighter shader on a
  GPU-limited NVIDIA card; the bottleneck here is
  another one.
- Heap batch: bulk heap copies go to a plain list
  instead of one map entry per copy, the step the
  shadow proved with no divergence (256 compares).
  On divergence or past the limit it falls back to
  today path by itself, counted in the log once a
  minute with picked_ms. Switch in Advanced, on in
  the install.
- Count dropped draws: reason by signature once a
  minute (being made, refused, untranslated, builder,
  unknown and others), reconciling with the total.
  Counting only; the fix comes from the number, next
  version.
- Count join waits: the cause of the remaining wait
  (queued with a worker sleeping, all busy, no
  queue), without changing who wakes. Counting only.
- Lean playing combo: heavy diagnostics out of the
  playing default (they stay in the measurement
  profile), light one-minute judges kept. Declared
  diagnostics exception, switch to turn back on.
- Out, with reason: translator SCAN/LICM (retranslates
  everything, no AMD proof, census first), dropped
  and join fixes (counter first). No fps gain declared
  without the test in the same dense area.

## V4.23 - Mandy 2.1.0 audit: shader census, sharpness, cache and sound

- Mandy 2.1.0 (Oreo) was found and audited from its
  public notes: their jump is a lighter shader
  translation on NVIDIA cards (AMD was not even tested
  by them), with no picture setting lowered. What
  enters here is what is safe and measurable on the
  RX 9070, without swapping the base or copying code.
- Count replaced shaders: one log line a minute with
  how many programs our code replaces, refused and
  untranslated. Counting only; the translator is
  untouched until that number sizes the hand-written
  set.
- Texture sharpness in three levels on the same
  picker: original, sharper (the level already in
  use) and very sharp, shimmer cost named.
- Disk cache limit picker (8/16/32/64 GB): decoded
  data kept ready on disk, always leaving 10 GB free.
  The bound is named in the log.
- Sound on its own threads gained a switch (already
  on at high priority).
- PS5 Pro (AMD) card with honest numbers: FSR Balanced
  is 58.8% per axis, ~1506x847 at 1440p.
- Out, with reason: DLSS/Reflex/MFG are NVIDIA; their
  PS5 Pro preset lowers to DLSS+FG, ours is a
  measurement cell; Russian already existed; an 8 GB
  cache cap would regress with 44 GB already kept and
  disk to spare. No fps gain declared without the
  driving test in the same dense area.

## V4.22 - own technology: comparable session, route, governor, census

- Comparable session: a sibling file beside the metrics
  CSV (build, console, resolution, upscaler, frame
  generation with factor, vsync, effective switches and
  named overrides) and a summary log line each minute
  and on clean exit. The A/B comparator warns where the
  sessions differ in that, without blocking. The CSV is
  unchanged.
- Texture route: a local list of kept-texture codes of
  your route only (no game file), counted each minute.
  Protecting the route in kept memory exists but ships
  off, waiting for the counter to show the route fits.
- Single pressure governor: one decision coordinates
  memory shedding under pressure, cheapest first. It
  ships in shadow (only notes what it would do);
  enforce acts only at the light level and holds the
  old governor in shadow so nothing sheds twice.
- Pass/submit census: shadow counters for zero-work
  draws, repeated barriers and submission batching; an
  exact repeated texture barrier in one call is given
  once, behind the barrier batch already on. Honest
  switches for submit coalesce/ahead, already on via
  the preset, with a warning where the extra diverges.
- Detile: byte counters by path and reason (including
  the gates before the card), swapped labels fixed. A
  bigger arena only with that number in hand; floor 1
  and the group stay out.
- No FPS gain declared: counters, a shadow, an index
  and switches; the test is driving the same dense
  area, saying done, and reading the new lines.

## V4.21 - three missions: textures, queues/memory, pipeline cache

- Textures: a new counter for the time until a texture
  shows sharp, stage by stage (decode, detile, admitted,
  recorded, resident, first draw), log only. A sampled
  shadow checking the plain heap copy list against the
  current map; touch and whole-pass wait counters behind
  the existing probe. Nothing changes in game.
- Queues/memory: one counter line (requested/admitted/
  refused, governor, kept copies, landing, card memory).
  Honest switches for the fast unpacker and kept copies
  (2048/1536/1024 MB); background saves exist but ship
  off. The preset keeps the governor in shadow over the
  enforce switch: the page now says so, effective mode
  unchanged.
- Pipeline cache: the exact reason when the cache is not
  reused (including a new driver folder), reuse/miss
  counters by reason, rate and time left in the log, the
  overlay and Prepare shaders, with a final summary.
  Carrying the cache across driver folders exists but
  ships off, waiting for its on-card test.
- No FPS gain declared: counters, a shadow and switches;
  the test is driving the same dense area and reading
  the new log lines.

## V4.20 - organised launcher: Advanced on top

- Advanced left Support: it is now its own area on the
  top bar, next to Game & mods, with no hidden panel to
  open. Support keeps only support, logs, saves, cache.
- Console (Series X/S) moved to the top of Home, right
  before the engine presets: choice number one visible
  without scrolling. Presets still show a diff before
  applying and can be undone; nothing applies on open.
- Approved hero kept, F9/F10 untouched, no engine
  behaviour changed. No gain claimed.

## V4.19 - GPT six-front audit (picture, CPU, GPU)

- Picture: new high-detail material distance switch
  (half scale to full, turning off returns to half),
  activated on Diego's install; texture upgrades 10 to
  20 on his install. Against material blur, with the
  streaming/memory cost declared on the switch.
  Launcher/F10 divergence now also names distance and
  upgrades.
- CPU/reads: new switches for read helpers sharing the
  processor, unpacking reads in one go (a refused read
  falls back to the old way) and first texture copy
  first on read and on arrival, activated with the
  switch to turn off. Fix: the arrival queue's 250 ms
  escalation never fired without counters on; now it
  does. The log says how many read helpers started and
  where the number came from, and which unpacker ran.
- New counters, log only: why one card queue waits for
  the other, culling programs outside the protected
  chain, join overflow cause (minimum depth and bottom
  age) and new copy-pass phases (lock, snapshot, kernel,
  loop, bulk).
- Startup log: a missing pipeline manifest now shows in
  the normal log, and the effect cache says both reasons
  when both hold.
- Out with a reason: the true compute queue stays off
  (suspected of closing while loading), the 6 culling
  programs land first as counting, and the effect
  manifest is a process decision, not a silent fix.
- No FPS gain is claimed: the judge is a driving test in
  the same dense area, with the log read after.

## V4.18 - ranking pack (Vodka, Funk, OceanDrive, Tequila, Mothercore, Dagorhir)

- Piece-by-piece audit of the ranking builds against our
  code: what we already had was not duplicated (grouped
  card notices, on-screen textures first, paced uploads,
  AMD compiler protection and the read-helper floor were
  already active); what was missing landed behind switches
  in Advanced, off in code and activated on Diego's
  install to test, always with the switch to turn off.
- New: skip state-only lists, clamp giant card compute,
  check textures without locking, on-screen textures first
  and expected textures early (their own switches), pick
  textures without locking, clean memory in batches,
  precise frame pacing, merge card checks, count black
  flashes in the log, visible AMD compiler protection and
  sharper textures under FSR (soft, no doubled offset).
- Diagnostics off and not activated: keep reads on disk
  (it caused second-long hitches) and no effect
  replacements (the picture may break and effects are
  rebuilt).
- Out with a reason: holding an old texture against
  flashes, skipping a check without proof and merging a
  copy across a gap land first as counting/proof, not
  blind; Dagorhir code is not copied (license) and
  Mothercore becomes the diagnostic question above.
- No FPS gain is claimed: the judge is a driving test in
  the same dense area, with the log read after.

## V4.17 - reduced ray tracing + no-hits diagnostic

- **Reduced ray tracing** (new switch in Advanced, off in
  code and activated on Diego's install to test, always
  with the switch to turn off): lowers ambient light,
  reflection and light shadows to the minimum, where they
  sit at the game's default today. Simpler picture, may
  look darker; applies next start. Turning off returns to
  the game's default. Ultra quality and the high quality
  groups win over this minimum.
- **Diagnostic: ray tracing with no hits** (new switch, off
  and not activated): only to measure what ray tracing
  costs -- no ray hits, the picture breaks on purpose and
  effects are rebuilt on first start. Not for playing.
- No FPS gain is claimed: the judge is a driving test in
  the same dense area, with the log read after.

## V4.16 - big pack: 1.9.6/1.9.7 pieces + CPU cells

- **Clancy 1.9.6/1.9.7 pieces with no switch**: card
  capabilities in the log, ray-tracing geometry with no
  index buffer, one decode per program, a refused view
  becomes a null view, a buffer leaves its class before a
  writable view, true point sampling, buffers kept for the
  next user.
- **New switches in Advanced** (off in code; the safe ones
  activated on Diego's install to test, always with the
  switch to turn off): group card notices, reuse free
  space, log without stalling, check memory 1 in 16, build
  the list only if needed, leave early with no send, four
  effect helpers, texture budget per frame, frames
  generated by the AMD card (FSR generation only), time
  phases 1 in 4 and protect video memory.
- **Visible image decision, off**: partial reflection
  cleanup and quality groups (high shadows, high ray
  tracing, high reflection and light). Turning one on
  costs card; turning it off returns to the game's default.
- **Complete divergence warning**: exposure, sharpening,
  texture detail, crowd, traffic and the quality groups
  are named too when F10 diverges. XeSS/off generation
  clears the file's residual generator.
- **Card time by phase gains** detile and XeSS inputs as
  stretches of their own (counter on only).
- No FPS gain is claimed: the judge is a driving test in
  the same dense area, with the log read after.

## V4.15 - F10 divergence warning + dense-area audit fixes

- **Warning when the game menu (F10) diverges from the
  launcher**: if F10 changed the upscaler (e.g. Quality in
  the launcher, Ultra Quality in game -- a third more
  pixels), vsync or frame generation, the Quality page
  shows both values. Nothing is overwritten: make the
  launcher match if the change was intended, or change it
  back in F10.
- **Higher, not top, priority for the heavy phases** (same
  switch): one step below the maximum, so it cannot invert
  against whoever holds the descriptor ring or jump ahead
  of sound and input. The manual setting can still ask for
  the maximum.
- **The phase order now counts itself in the log**: batches,
  phases placed at a batch's start, phases moved at a pop,
  batches too big to reorder and batches with no room --
  every ten seconds. A batch that will not reorder no
  longer holds the threads' wake to the end; the order they
  take phases in does not change. Reordering also no longer
  allocates memory while holding the ring's lock.
- **Card-readback measurement sampled** (same switch,
  counter only): classifies 1 in every 16 landings instead
  of all of them, and the log declares the sampling. In
  the dense area it cost 0.5 ms a frame on average (6.4 ms
  peak) just to log; the figures are now the sampled
  landings' own, not extrapolated.
- **Diagnostic counters gain the preparing split by stage**:
  with them on, the log carries each preparing stage's time
  (write-watch asking, small/heap send, sparse, card
  before...) with average, maximum and histogram every
  thousand submissions. Counter only; off, nothing changes.
- No FPS gain is claimed: the audit's dense area at 20 FPS
  was Ultra Quality switched on in F10 over an already full
  card, plus diagnostics left on for playing. The judge is
  a driving test in the same area, with the log read after.

## V4.14 - heavy phases first + 1.9.6/1.9.7 cells

- **Heavy phases first** (Clancy 1.9.6 piece, on by
  default there and here, with the switch to turn off):
  the recording threads take the heaviest render phases
  before the light ones, so a long phase does not hold
  the whole frame. Lists are submitted in the game's
  order: same picture. Their test on a six-core processor
  saw +13-20% FPS when CPU-bound; here no gain is claimed
  without a driving test.
- **Top priority for the heavy phases** (off by default
  in code, activated on Diego's install to test, with the
  switch): the two heaviest phases jump ahead of
  everything while they run. May affect sound and input
  on few-core processors.
- **Headlamp without the broken sparkle on AMD** (on by
  default, with the switch): removes the TV-static
  sparkle from lamp lenses; the lens stays drawn.
- **More memory for textures on a 16 GB card** (off by
  default in code, activated on Diego's install to test,
  with the switch): the streamed pool budget rises from
  the Series X value to up to 12 GB within the card's
  limits, against blurry textures. Uses more video
  memory; the log says whether it rose.
- **Lighter sound for the processor** (off by default in
  code, activated on Diego's install to test, with the
  switch): AVX2 sound decoding, same samples.
- Corrections with no switch, from 1.9.6: a commit
  Windows refuses for its limit is asked again for a few
  seconds before failing; an upload that gives up wakes
  its waiters; copy-back holds its source; a panicking
  texture read does not stall the drain.
- **Measure card readback** (shadow counter, log only,
  off by default in code, activated on Diego's install
  with the switch): logs how much data comes back from
  the card to the processor, how much of it is unchanged
  (in 256-byte chunks) and what verifying ownership
  costs. It skips nothing, reuses nothing and changes
  nothing in the game; it exists to decide, with our own
  numbers, whether sending only what changed could ever
  pay here. No gain is claimed.
- Out of this version, with reasons: background residency
  and the spill guard from 1.9.6 conflict with our
  already-modified residency code and wait for a measured
  redesign; barrier batching, slab reuse, small heaps and
  async log stay out (AMD risk or small cards); shader
  cleanup passes only one at a time with visual proof,
  the F16 lesson. No FPS or texture gain is claimed
  without a driving measurement.

## V4.13 - exact cells + shadow counters + simple texts

- Advanced > Test settings gains six exact cells (off by
  default in code, **activated on Diego's install to test,
  with the switch to turn off**; same result, same bytes,
  one factor per cell): **copy only what changed** and
  **check once** in fast preparation (the proof still runs
  every pass, nothing sampled), **helpers without extra
  queue**, **check card pieces as a group** and **fetch
  with one wait** (HLSL, byte-for-byte gate on the RX 9070)
  and **send copies without repeating setup**.
- New shadow counters, log only: submission-split
  histogram/maximum/population, C++ kernel counters on the
  compare line, resolve split in the probe and fetch groups
  on the card-passes line.
- **Effects group reading** and **only count repeats** ship
  **off**: they retranslate on the first start and do not
  stack with the F16/card-times bracket in progress. When
  on, they compose their bit into the mask the preset
  already chose instead of being annulled by it.
- Visible warning on Graphics when the reflection/
  indirect-light noise reducer is off with no replacement:
  nothing is restored silently, restoring is a decision
  with a cost. No graphics behavior changes.
- Every Advanced description is now short and simple, with
  no internal variable name; manual-value warnings show the
  setting's simple name. Text only.
- V4.12 correction (judged a downgrade by eye): F16 cell
  text corrected (it changes rounding, not exact) and, by
  Diego's call, F16 and card-times stay **off in his combo**
  (diagnostic/retranslation only in a measurement session).
  Retranslate with Prepare shaders to leave the F16 cache
  before judging the picture.
- Loading-crash suspects (group/async/dynamic) stay off.
  No gain declared without Diego driving the same route,
  frame generation off, and the log read.

## V4.12 - CPUxGPU: GPU phase times + exact F16 + detile LDS + hold without clone

- Advanced > A/B cells gains four cells (off by default in
  code, **activated on Diego's install to test, with the
  switch to turn off**): **GPU time by render phase**
  (`CLANCY_CARD_TIMES`, diagnostic: where the frame's GPU ms
  go; perturbs the measurement, judge on both sides of an
  A/B), **Exact F16** (`CLANCY_F16_NATIVE`, same bits, fewer
  instructions; first open retranslates shaders), **Detile
  job-list via shared memory** (`CLANCY_DETILE_JOBLIST_LDS`,
  record loaded once per workgroup, same bytes, byte-for-byte
  gate) and **Heap hold without the double clone**
  (`CLANCY_HEAP_HOLD_MOVE`, needs K1). Diagnostic counters
  gain the hash/compare passes line over copies (log only).
  Loading-crash suspects (group/async/dynamic) stay off. No
  gain declared without Diego driving and the log read.

## V4.11 - roadmap: detile floor of 2 + K2 shadow + warm compute + native TAA

- Advanced > A/B cells gains three cells (off by default in
  code, **activated on Diego's install to test, with the
  switch to turn off**): **Detile job-list small segments**
  (`CLANCY_DETILE_JOBLIST_SMALL`, floor 4 to 2 pieces; 44%
  of segments fell back too_small), **Heap K2 shadow +
  probe** (counters only, nothing skipped; decides the next
  heap step) and **Warm compute pipelines**
  (`CLANCY_PIPELINE_PREBIND=compute`, the Jaxe piece
  reimplemented, counted in the log). Diagnostic counters
  gain detile/vodka/indirect (log only) and staged-null
  gains slot repeat age.
- The upscaler picker gains **the game's own TAA at native
  scale** (full render, costs FPS/VRAM): an image option,
  not on by default. Forced committed ray-query, texture
  override and beyond-title full reflections stayed out
  with reasons. The loading-crash suspects (group, async,
  dynamic chunk) stay off.
- No gain declared without Diego driving and the log read
  afterwards.

## V4.10 - heap K1: C++ kernel emission + divergence counter

- Advanced > A/B cells gains **Heap kernel C++ emission
  (K1)** (`CLANCY_HEAP_KERNEL_EMIT`, needs the K0 shadow;
  off by default in code, **activated on Diego's install to
  test, with the switch to turn it off**): candidates from
  the C++ watch index with no `by_watch` scan, refresh from
  bulk spans, plain owned copies under one lock - the heap
  pass at a 7.36 ms median in the 17/12 log. Every pass
  still span-compares against Rust before use; a divergence
  falls back that same pass and disables the kernel.
- Divergence counter in the log every 1,000 passes
  (candidate compares, span compares, emit passes,
  divergences, disabled): divergences 0 with compares
  climbing is the gate evidence, not silence.
- pt/en texts, other languages in English; extra keeps the
  last word, no preset enables it. No gain declared without
  Diego driving and the log read afterwards.

## V4.09 - descriptors/CopyBatch/C++: toggles + shadow counters (opt-in OFF)

- Advanced > A/B cells gains: dynamic chunk 1024
  (`CLANCY_DYNAMIC_CHUNK=1024`, less descriptor heap lock,
  remainders retain slots - cost said), async compute
  (`CLANCY_ASYNC_COMPUTE`, a true compute queue, can regress
  with a full GPU) and three counting-only shadow counters,
  no behaviour: `CLANCY_REMAKE_STATS` (unchanged/away/null
  remakes + time, no skip), `CLANCY_COPY_FLUSH_STATS`
  (copy-queue sends/runs/submissions, no single-flush and no
  enhanced barrier on AMD) and `CLANCY_ROOT_STATS`
  (root-signature DWORDs and promoted/refused, no
  promote/reorder). Detile job-list/group and the K0 kernel
  were already toggles (V4.06); K1/K2 did NOT enter without
  the K0 gate on the route. Texts pt/en, other languages in
  English; off, nothing reaches the environment, extra has
  the last word, no preset turns them on.
- No gain claimed without Diego's A/B, same route, no frame
  generation, one factor at a time.

## V4.08 - Ryzen/paging/bindless cells (opt-in OFF)

- Advanced > A/B cells gains ten new cells, all off by
  default with visible cost (pt/en; other languages in
  English): thin 6 to 5/4 (`CLANCY_THIN_THREADS`), thin
  priority on demand (`CLANCY_THIN_PRIORITY=demand`),
  DirectStorage 6 to 4/3 and early makers 4 to 2/3 (they win
  over the preset value, said on the page; a different manual
  `extra` value still wins), reserve1 (`CLANCY_CORES`),
  in-world pipeline 3 to 1, recording 5 to 6 with the declared
  cost of turning the title's async compute off, paging
  heartbeat counter-only (`CLANCY_PAGING_HEARTBEAT`: the two
  unbounded waits wake every 50 ms and count the wait; nothing
  is released), kept trim outside the MIPS lock with a
  512-entry/512 MiB per-look cap (`CLANCY_KEPT_TRIM_OUTSIDE`)
  and hosted retry in the launcher (`CLANCY_HOSTED_RETRY`, the
  engine already had it). Governor enforce and the staged-null
  fix did NOT enter: only with a counter condemning; the
  staged-null counter by reason joins the descriptor census.
- No gain claimed without Diego's A/B, same route, no frame
  generation, one factor at a time.

## V4.07 - complete diagnostic counters (opt-in OFF)

- The "Diagnostic counters" switch (V4.06) now also turns on
  `CLANCY_DS_STATS` (DirectStorage queue/inflight/histogram/
  waits/fallbacks) and `CLANCY_TEX_AGE` (texture age and
  deferred-visible, the drain A/B's judge), which had been left
  out. Two new log-only flags join it, off by default and set
  by the same switch: `CLANCY_DXGI_BUDGET_LOG` (the DXGI
  budget/use/reservation line that was already queried,
  promoted from debug to info on the same cadence, no new poll
  or shed) and `CLANCY_FLAG_DUMP` (a one-time alphabetical dump
  of effective/absent flags at startup, so the diff between
  A/B legs is only the cell). Cost visible in the switch note
  in all 11 languages: log volume and a tiny CPU cost, identical
  on both sides. Off, no flag reaches the environment; `extra`
  still has the last word and no preset touches the switch.
- No FPS or texture gain is claimed: this is the counter
  baseline for Diego's A/B, same route, no frame generation,
  one factor at a time.

## V4.06 - A/B cells in the launcher (opt-in OFF) + honest DirectSlab counter

- Advanced gains an "A/B cells (opt-in, off by default)"
  section with five switches, the cost visible in each note
  and none on by default: visible texture does not wait for
  the queue (`CLANCY_DRAIN_VISIBLE_EXTRA_MB=12`, the V4.04 fix
  that was stalled for lack of a switch), diagnostic counters
  (`CLANCY_MIP_GAP` + `CLANCY_DESCRIPTOR_CENSUS` +
  `CLANCY_DRAIN_STATS`, counters only), detile job list
  (`CLANCY_DETILE_JOBLIST`) and grouping across arena rolls
  (`CLANCY_DETILE_JOBLIST_GROUP`, disabled until the job list
  is on, so it is never a dead button), and the C++ heap
  kernel K0 shadow (`CLANCY_HEAP_KERNEL`, compare only;
  emission stays Rust). Off, no flag reaches the environment;
  `extra` still has the last word and the override is listed
  on the page. No engine or image preset touches these
  switches/flags, so applying a preset never reapplies over a
  choice made here; the switches ride a configuration profile
  and persist in `launcher.ini` like every other choice.
  Texts in Portuguese and English (the other languages fall
  back to English, as the project pattern has it).
- DirectSlab counter fixed: waste always read zero because
  the caller passed the already-rounded length as both asked
  and allocated. The real waste (allocated class minus asked)
  is now counted, with scratch chunk rolls and new chunks,
  only while the cell is on and with no behaviour change. A
  unit test locks the waste.
- No FPS or texture gain is claimed: each cell is judged in
  Diego's A/B, same route, no frame generation, one factor at
  a time (counters on both sides).

## V4.05 - launcher rebuilt: big hero, Quality in one row, no dock on Home

- Bigger default window (1280x800, 760x540 responsive minimum) and
  a single top bar: brand, areas as nav pills (active on the
  orange-to-pink gradient), updates/language.
- Home without the square summary dock and without a duplicated
  PLAY: a big full-width hero with our own layered procedural art
  (violet/pink sky, big sun, hazy far skyline, near skyline with
  lit windows and varied roofs, water with reflection), two-line
  title, one gradient PLAY, readiness and autosave on the veil,
  close-on-play and LivePix discreet at the edges. The dock with
  summary and PLAY stays on the other areas.
- Quality: the 5 image presets as equal cards, one row, visible
  without scrolling at the default size -- Performance, Balanced
  (Series S), Detail (Series X), PS5 Pro (AMD) and Max
  (Cinematic) -- with internal render, GPU cost and the derived
  ACTIVE seal (cyan edge, pink glow). Texture always full; frame
  generation, output resolution, extra and folders untouched;
  applying shows the diff, saves a backup and can be undone. PS5
  Pro (AMD) stays an honest diagnostic cell: FSR Balanced
  ~1485x835 at 1440p, no Ray Reconstruction, no equivalence
  promise, never a default or suggestion, only where FSR is the
  path.
- Readiness as a strip of 5 equal cells under the cards; compact
  search in the Quality section header.
- Motion with a job: staggered entrance (hero, cards, strip),
  hover/press on cards and buttons, nav pill and crossfade on tab
  change, light hero parallax and subtle life in the art (stars,
  reflection), all off under Windows reduced motion and no
  continuous repaint outside focused Home.
- Persistence kept (launcher.ini is the source of truth, no F10
  sync on open); our F9 and F10 untouched (diff gate: launcher,
  texts, changelog only). No fps gain claimed: this is the
  launcher.

## V4.04 - launcher hero + image presets; visible texture does not wait for the drain cap (opt-in)

- Home becomes a real launch screen, in the larp-more-better
  universal layout pattern but with our own art and identity:
  a procedural sunset hero (city, bridge, striped sun) in the
  graphite/pink/orange/blue palette, a big BIGBIG title, a
  dominant PLAY on the hero (the dock keeps its own on every
  area), a visible "Saved automatically" state, readiness chips
  and search right below. No image asset, no borrowed art.
- Comparable image preset cards on Home: Performance (FSR
  Performance ~50%/axis), Balanced (FSR Quality ~67%), PS5 Pro
  (AMD) (FSR Balanced ~58%, ~1485x835 at 1440p), Detail (FSR
  Native 100%) and Max (Native + AF 16x + AMD distant texture).
  Texture always full; frame generation, output resolution,
  extra and folders untouched. Applying shows the diff first,
  saves a backup and can be undone; the ACTIVE seal is derived
  from the current values. PS5 Pro (AMD) is a diagnostic pixel
  cell, with no Ray Reconstruction and no equivalence promise,
  never a default or a suggestion, and only shown where FSR is
  the path.
- V4.03 persistence kept (launcher.ini is the source of truth,
  no F10 sync on open); our F9 and F10 untouched.

- Urgent report of long-delayed placeholder textures; the
  16/12/2026 session log (10 min driving, V4.03) measured: once
  taken, uploads land within 1 frame and flips average 0.42
  frames, but the 12 MiB drain cap deferred 13,358 group-events
  before upload, 1,097 of them visible on screen. The wait is in
  the queue before the copy, not in the copy. Kept mips saturated
  at the 2048 MiB ceiling (1990-2047) and VRAM at 11.6/13.7 GB of
  budget recorded; descriptor census and wanted-vs-shown mip
  counters were off, so no data this session.
- New opt-in `CLANCY_DRAIN_VISIBLE_EXTRA_MB=<MiB>` (off by
  default, clamped to 64 MiB, runtime-only): a visible mip group
  may pass the drain cap spending an extra per-drain allowance;
  invisible groups stay cap-bound, and off the selection is
  identical to before (test-locked). Suggested A/B value: 12. No
  gain claimed without an A/B on the same route without Frame
  Generation, reading deferred-visible in the TEX_AGE line and
  the 1% low.
- Our F9 and F10 untouched; launcher.ini preserved on deploy
  (FSR Quality upscaler is the player's choice).

## V4.03 - tuned launcher: preset cards and readiness chips

- Inicio becomes the start screen: the existing engine presets
  (Default/Streaming/experimental Turbo) as comparable cards in
  BIGBIG's palette (graphite/pink/orange/blue), an ACTIVE seal on
  the active preset, a custom seal when the configuration was
  edited outside the preset, a suggestion for this machine by VRAM
  (16 GB: Streaming; never the experimental one, never a degraded
  texture/upscaler config). Applying uses the same diff dialog and
  the same Undo as Support; nothing is applied just by opening the
  page, no FPS number on a card.
- Readiness chips on Inicio, real state only: game folder,
  profile/extra overriding, known update, shaders (first start
  compiles) and game already running. Only what already blocked
  blocks (no game folder, game running); a warning never stops
  PLAY.
- Persistence fixed (urgent report: settings did not save and
  had to be re-set at every opening): launcher.ini is the source
  of truth on open -- the F10 sync no longer overwrites the saved
  choices with what the game wrote in its settings; picker/slider
  keep a saved value they do not offer instead of resetting it to
  the first choice on a page visit; a failed save stays pending
  and retries (before it was marked saved and the choice was
  silently lost), with an fsync before the atomic rename.
- Quality opens with the preset/custom summary, the same source of
  truth as Inicio. No new F10 (ours stays), F9 untouched with a
  diff gate, LivePix out of the start path. A real capture for
  Diego to judge waits for the opening he authorizes; no FPS gain
  claimed.

## V4.02 - image options in the launcher + RT hold 1.9.5 opt-in OFF

- New switches on the Quality page, off by default, cost visible in
  the text: anisotropic filtering 16x (`anisotropy_16x` ->
  `CLANCY_ANISOTROPY=16`, the engine already had it; ~3-5% FPS at
  1440p on official Clancy's RX 7800 XT, local cost not quantifiable
  without an A/B) and sharper distant textures AMD 11 GB+
  (`amd_texture_distance` -> `CLANCY_AMD_TEXTURE_DISTANCE=1`;
  distance 1.5 runtime-only, a chosen value other than 1.0 kept,
  nothing written to settings; both together ~13% in the upstream
  reference). Where `extra` (a preset) already sets the variable,
  the page names the divergence instead of the switch looking like
  the truth. The AMD switch only shows where it can serve
  (AMD 11 GB+ or an unknown card).
- RT hold in Clancy 1.9.5's form, never 1.9.4's:
  `CLANCY_RT_HOLD_FRAMES=60` holds RT dispatches for the first 60
  tracing frames, once per session; pause/map/loading never
  retrigger it (a test locks that). Opt-in OFF, runtime-only.
  1.9.4's gather barrier and FSR FG hold stay out of this version,
  declared; the new shader translation/epoch too.
- 1.9.4 fixes checked selectively: sharing-violation read retry and
  device-removed diagnostics already had local equivalents and were
  not duplicated. No FPS gain claimed without a one-factor A/B,
  same route, no Frame Generation. Credit: the switches and RT
  hold are Clancy 1.9.4/1.9.5's (ka1qux), reimplemented; see NOTICE.

## V4.01 - remaining Bogdy/LARP opt-in OFF

- Geometric DirectSlab in GPU_UPLOAD scratch (`CLANCY_DIRECT_SLAB`), heap-direct ratio counter, safe sendprep decision/vetoes (`CLANCY_SENDPREP_SPLIT`), bind-only prebind (`CLANCY_PIPELINE_PREBIND`), VRAM guard hysteresis 90/88/85 (`CLANCY_VRAM_GUARD`, shadow first), shader compile counter, `CLANCY_CORES=reserve1/2/3`. Existing equivalents not duplicated. All OFF, no gain claimed without A/B.

## V4.00 - the big turn: a launcher that reflects the game + opt-in OFF engine (impl322 integration, renamed from V3.22 by Diego)

- Integration of fronts A-E: the GPT V3.21 diagnostics, the
  launcher (front B), the engine (front C), config/profile
  restored from the good base (front D) and the audit (front
  E). Every new performance piece is born opt-in OFF and
  runtime-only; no engine default changes. No FPS/texture gain
  claimed: NOT QUANTIFIABLE WITHOUT BENCHMARK (A/B one factor
  at a time, same route, no Frame Generation, each opening
  asked by Diego). F10 comes after V4.01.
- Detile: a panic-poisoned scratch pool is now discarded whole
  AND the poison is cleared (`clear_poison`), with an
  injected-panic test proving the discard, the cleared poison
  and retention after recovery (before, the fresh pool was
  discarded again on every lock). `Prepared` documents its
  lifetime invariant via `gpu_holds`, no fence wait in Drop.
- V400 profile captured from the good V319 base (texture full,
  FSR native, vsync off, the good base's FG), not from the
  degraded config (FSR Quality/FSR FG/vsync on) that was
  installed.

- Bogdy/LARP audit checked piece by piece: heapfeed mapped-direct
  (GPU_UPLOAD), governor/pressure zones, submit coalesce/ahead,
  mesh warm, descriptor census, thin/subrender/DS/early threads
  and wave32/shader-opt/fast-fp already had equivalents and were
  not duplicated. What had no proof entered as the OFF counter
  `CLANCY_BOGDY_AUDIT_STATS=1` (geometric place-slab, sendprep
  candidates, prebind candidates outside mesh, AMD VRAM guard at
  88%): nothing is slabbed, split, prebound or trimmed differently.

### A launcher that reflects the game (front B)

- Catalog of the published versions with each zip's SHA-256 shown
  before any click; installing stays a click after a question, never
  silent, and checking on open can be turned off (`check_updates`).
- One-click rollback to the previous version: binaries and profile
  kept together in `backups\previous-version` with a hash manifest
  verified before restoring; the version left is kept in its place
  (the rollback is reversible). Cache and saves untouched.
- Redacted report with preview: the preflight shows the redacted
  text (user, PC name and any `Users\<name>` taken out) before
  writing anything; the crash report goes through the same redaction.
- Opt-in crash minidump (`crash_minidump`, off by default): per-user
  Windows Error Reporting writes a small dump to `logs\dumps`,
  newest 5 kept, nothing sent anywhere.
- Informational memory on the Quality page: the 8 GB saving visible
  where it applies, off and said so on a 16 GB card, no economy
  preset.
- The launcher reflecting the game: the profile chip clears when a
  profile choice is edited; `extra` winning over the screen shows as
  a diff; an inert `CLANCY_POOL_NATIVE` (default budget, card of
  10 GB or more) warns; `fg_backend=streamline` where it cannot run
  warns and a stale `menu_style.ini` is forced back to `ngx`. A test
  of the option -> profile -> env chain.
- Victory Bogdy launcher ideas reimplemented in our own code, credit
  in NOTICE. No FPS gain claimed; F10 comes after V4.01.

### Engine: 8 GB, descriptors and counters (front C; opt-in OFF)

- Selectively integrated the vodkafps-a (wait/miss/bind/owned
  counters), vodkafps-b (yield/warm/sparse) and vodkafps-c
  (upload/prefetch) branches, all OFF and runtime-only.
- CLANCY_VRAM_SAVING=1 (OFF): the 8 GB form under pressure only -
  budget at most 10 GiB and use at or past
  CLANCY_VRAM_SAVING_TARGET_PCT (88) percent: kept-mip ceiling
  falls to 1024 MiB and placed-buffer heap pieces are chosen true
  best-fit. Bigger cards (16 GB included) or no pressure:
  inactive, logged by reason, nothing changes.
- CLANCY_PIPELINE_DEFER=1 (OFF): the first ask for an unmade
  non-lasting, non-cull, non-quad pipeline defers instead of
  waiting (that frame's draw drops); the next ask waits in full.
- CLANCY_HEAP_TRIM_EMPTY=1 (OFF): under VRAM pressure an empty
  card heap's spare is released at the once-a-second sweep
  without the 5 s idle wait.
- Counters OFF: CLANCY_QUAD_MASK_STATS (variants
  asked/made/kept/skipped), CLANCY_INDIRECT_STATS
  (ExecuteIndirect by reason, stride 12 apart) and
  CLANCY_DESCRIPTOR_CENSUS (dynamic ring owners, unknown=0).
- Detile job-list GROUP checked: it already exists OFF
  (CLANCY_DETILE_JOBLIST_GROUP, inert without
  CLANCY_DETILE_JOBLIST).
- No default changes, no gain claimed: NOT QUANTIFIABLE WITHOUT
  BENCHMARK. A/B one factor at a time, same route, no Frame
  Generation, each opening asked by Diego.

### Vodkafps-b (remaining Vodka 0.7.6/RDNA pre.4 pieces; opt-in OFF)

- CLANCY_THIN_STREAM_YIELD=1: a translator on a background list
  nobody waits on yields its core every 4 chunks (never while a
  submission drains, on a required list, with a waiter, or inline);
  yields counted on the CLANCY_THIN_WAIT_STATS line.
- CLANCY_DS_YIELD=1: a DirectStorage I/O worker yields its core
  after every 4 finished jobs, before the next read; landing never
  yields (it publishes texture completion).
- The parallel heap pass (pre.4) is NOT ported: one mutable picks
  map under one lock, coupled to the kernel, device-removed check
  and spans; instead CLANCY_HEAP_BURST_STATS=1 counts slots/pass in
  64/1024/8192 buckets with mean ms, a line every 256 passes, to
  judge whether bursts pay for that redesign.
- CLANCY_WARM_VRAM_CAP=1: the resident drawn-pipeline cap scaled by
  VRAM (1/32 of the card at ~70 KiB/pipeline, clamped 1500..12000;
  16 GiB = 7489) instead of the fixed 6000; an explicit
  CLANCY_DRAWN_CAP and the uncapped lift still win.
- CLANCY_SPARSE_CHECK=1: a diagnostic validating each
  UpdateTileMappings batch and the sparse registry invariants,
  counting and warning without altering any mapping.
- All opt-in OFF and runtime-only; no default changes, no fps gain
  claimed: NOT QUANTIFIABLE WITHOUT BENCHMARK. One-factor A/B, same
  route, no Frame Generation, opening requested by Diego.
### Vodkafps-c (upload queue/latency + velocity prefetch; opt-in OFF)

- CLANCY_UPLOAD_LATENCY_STATS=1 (OFF, runtime-only): texture
  copy-queue counters - routed drain fence latency (upper bound,
  polled per drain), eligible work the byte gate or partitioning
  leaves on the graphics list, backlog and camera-speed
  distribution, one line every 5 s. No behaviour change.
- CLANCY_MIPS_SPEED_PREFETCH=1 (OFF, runtime-only): while the
  camera counts as fast (EMA + hysteresis), the copy-queue gate
  drops to 256 KiB and a set drain budget doubles. Not spatial
  prefetch: queued mip ops carry no world position to choose by.
- No default changes, no gain claimed: A/B one factor at a time,
  same route, no Frame Generation.

## V3.21 - descriptor exhaustion diagnostics (GPT)

- Dynamic descriptor allocation refusal logs now name the exact
  call site that requested the slots (`caller=` on the circuit
  breaker and no-free-run refusal logs; the reclaim-and-retry
  log did not gain the field).
- Texture ingress counters (`title texture ingress
  create/map/unmap/write/evented/video/feed`, every 1,000
  submissions, behind `CLANCY_TEX_AGE`): counting only, no
  behaviour changes.
- Diagnostic milestone only: it does not fix descriptor-ring
  saturation, texture quality/streaming or native FPS. The
  driving `failures` delta stays unmeasured until the session
  Diego asks for.

## V3.20 - fpsports (heap K2 shadow + detile joblist group; opt-in OFF)

- Rust: CLANCY_HEAP_K2_SHADOW=1 (OFF, runtime-only) classifies every
  heap_buffers refresh (owned/plain/exact/dirty/clean) without
  skipping anything: same set, same order, same holds. False-skip
  oracle (clean with copied bytes = proof failed, counted whole)
  and measured savable cost (clean_update_us - decide_us) per
  origin, logged every 256 passes. Decides whether K2 deserves to
  exist before any skip; gate: false_skip=0 and >=0.5 ms median or
  >=2 ms P95 per frame on the route.
- HLSL detile job-list: CLANCY_DETILE_JOBLIST_GROUP=1 (OFF,
  runtime-only, inert without CLANCY_DETILE_JOBLIST) groups
  non-consecutive segments of the same arena (A-B-A becomes one
  dispatch/table), with a two-level fallback never worse than the
  segmented path and group counters (attempts, merged, captured
  pieces, fallback by reason). HLSL kernel unchanged; only the host
  builds the table.
- fpsports research (no code): other ports/emulators converge on
  never blocking the frame, usage-profiled caches, no needless
  CPU-GPU sync, event-driven coherence and less per-draw work;
  read-only RE of the Xbox copy confirms DirectStorage as the
  streaming path, paged/scatter memory, Scarlett-swizzled textures
  and prebuilt batched BVH. GTA original untouched.
- No default changes, no fps gain claimed: impact NOT QUANTIFIABLE
  WITHOUT BENCHMARK. One-factor A/B, same route, no Frame
  Generation, opening requested by Diego.

## V3.19 - C++/HLSL/Rust cppnext (detile job-list gate + drain stats; opt-in OFF)

- HLSL detile job-list: fallback counted by reason (too small, no pass,
  plan declined, no table), totals as denominator, and logging even when
  everything falls back. Real-device gate on RX 9070: job-list and base
  byte-for-byte harnesses green with TILE8 off and on, separate
  processes, game closed. Flag stays OFF; one-factor A/B, same route,
  no Frame Generation.
- Rust: CLANCY_DRAIN_STATS=1 (OFF, runtime-only) with EMA, cap level,
  transitions/dwell, bytes, cap-vs-budget deferrals and selection time,
  so drain hysteresis can be judged with counters.
- C++ heap kernel K2 in its original form did not ship: the probe showed
  owned copies with no journal to skip by version; next safe piece is a
  shadow measuring savable cost without skipping anything.
- No default changes, no fps gain claimed: impact NOT QUANTIFIABLE
  WITHOUT BENCHMARK.

## V3.18 - clean317 cleanup round (robustness + dead code + docs; no gain claimed)

Read-only audits A (texture), B (code/flags) and C (robustness) of
V3.17, safe scope only: no gameplay default changes without proof,
no fps/texture gain claimed (impact is NOT QUANTIFIABLE WITHOUT
BENCHMARK, one factor at a time, same route, no Frame Generation,
opening asked by Diego). Another front's dirty `detile_gpu.rs`
(A1/A9) was not touched.

- **C1 guarded cache clear**: `clear_cache` canonicalizes and
  refuses a drive root, a `data` folder, the game/install folder,
  an ancestor of either, and a link; a link inside the cache is
  removed as a link, never followed. The dialog names the exact
  folder before deleting. Junction test included.
- **C3 profiles**: applying an empty/unreadable/unknown-keys-only
  profile is refused with a named error, no backup, and no reset of
  `extra` or the choices. Deploy profiles carry `PROFILE_KEYS` only
  (no paths).
- **C2/C6 fail-closed build/package**: build and package refuse a
  dirty tree (explicit `-AllowDirty` override), the build uses
  `--locked`, `Test-Zip` refuses duplicate/case-variant entries, the
  version format is validated, and `VERSION` says `--dirty` when the
  override is used. Self-tests cover the new cases.
- **C7 atomic writes**: the game's ini files (`set_ini_values` /
  `set_values`) go through `write_atomically` (pid tmp + rename);
  pid tmps in `Settings::save` and profiles too.
- **C8 logs**: `play.log`/`play-out.log` rotate to `*.previous.log`
  before truncating (the previous crash's log survives a failed
  spawn); bounded, safe pruning of metrics (newest 20) and logs
  (20), regular files directly in `logs` only.
- **B proven cleanup**: dead `mfg_loaded` removed, the ghost
  `CLANCY_KEEP_DRAWN` doc row removed (the real flag is
  `CLANCY_KEEP_DRAWN_PIPELINES`), the `CLANCY_WHEEL_SENS` comment
  citation removed; 31 `perf_flags.rs` flags documented in
  `docs/environment-variables.md`; `CopyQueuePhase` is `cfg(test)`.
- **One bool parser**: dlssd, latewarp and playstation read through
  `switch::flag`/`flag_in` with their defaults preserved (subframe
  still defaults on); a typo now warns and reads the default, never
  turns itself on.
- **build.rs**: the display version is shared in
  `build_support/display_version.rs` (one fallback, updated to
  V3.18; it was a duplicated stale V2.1).
- **A2 copy barrier**: `AccessAfter` covers
  `COPY_DEST | COPY_SOURCE` (the next run may read what the previous
  wrote); the barrier-list cast fallback is now counted. The AMD
  default (barrier off) is untouched.
- **A4/A3 cullfirst**: a cull-shaped program outside the chain logs
  once per name (the hole is visible); the two missing culls
  (water/ray-binning) join only with `CLANCY_CULL_FIRST_EXTRA=1`
  (opt-in OFF, runtime-only). A5 (wait ceiling) and A6 (drain head
  jumping the tier) stayed out: they change wait/drain behaviour
  and need their own design + A/B, recorded here.

## V3.17 - gptuse F1-F5 instrumentation + markers/dump probe (all opt-in OFF, no gain claimed)

All opt-in OFF and runtime-only in the manifest (an A/B toggle does
not cool the warm manifest), with no default, shader, DXIL or texture
change. No fps gain claimed: impact is NOT QUANTIFIABLE WITHOUT
BENCHMARK, one factor at a time, same route, no Frame Generation,
opening asked by Diego.

- **F1 complete hitch (`CLANCY_HITCH=1`, existing flag)**: the
  missing callers -- pipeline waits split compiled-here vs
  waited-for-worker, texture/preparing cost, Present, dropped draws;
  dominant cause by longest single-thread stay (not the sum) and a
  >=50 ms frame histogram by cause (pipeline/texture/card/not-noted)
  on the existing line.
- **F2 mip gap (`CLANCY_MIP_GAP=1`, `CLANCY_MIP_GAP_TOP=<0..64>`)**:
  wanted vs shown per texinfo as episodes with declared censoring
  (wanted_down/up, slot freed, reuse), time-to-sharp buckets, deficit
  level-ms/placeholder, size proxy labelled `proxy_*` (never a
  guessed car/terrain/person) and top-N contents for the manual
  checkpoint map.
- **F3 bytes in flight (`CLANCY_BYTES_FLIGHT=1`)**: a photo by stage
  (DirectStorage queued/running, landing, mip queue, texture-events
  queue; store writer in a separate column outside the total), each
  byte in one stage only, unfed stages `n/a`, plus the last drain
  chunk (groups/bytes/largest group).
- **F4 series V**: the visible subset of episodes via the
  handle-to-content join at the drain, and layer time (group
  recorded) apart from title time.
- **F5 configurable chunk (`CLANCY_MIPS_BUDGET_CHUNK_GROUPS=<1..16>`,
  default 16 = previous behaviour)**: the piece-size A/B factor;
  invalid values warn and keep 16, effective value logged.
- **Own PIX markers**: with forwarding on (`CLANCY_PIX_MARKERS=1`),
  coarse layer `SetMarker`s (`BIGBIG: mip drain`,
  `BIGBIG: texture drain`), no marker per draw and no
  WinPixEventRuntime shim; retail markers for RGP/RGD/.dxdmp still
  depend on the driver annotation mode.
- **DirectX Dump probe (`CLANCY_DUMP_PROBE=1`)**: at device creation,
  asks `D3D12_FEATURE_DUMP_FILE` and logs OS support, driver tier and
  options mask. Probe only: no overhead configured, nothing retained,
  no tool installed.

## V3.16 - selective Clancy 1.9.2+1.9.3, Vodka 0.7.6/RDNA pre.3/.4 and larp-amd 4.7.4 (all opt-in, no gain claimed)

### Selective Clancy 1.9.2 + 1.9.3

All opt-in OFF and runtime-only in the manifest, except: the copy-queue
global barrier off on AMD by default (RX 9070 stability, rollback
`CLANCY_COPY_ENHANCED_BARRIER=1`) and two flagless 1.9.3 fixes (allocator
mutex built at run time for an old VC++ runtime; crash log written in one
piece). No fps gain declared: promotion only by one-factor A/B, same
route, no Frame Generation.

- **Copy queue without the global barrier on AMD** (1.9.2 23052886f7):
  `CLANCY_COPY_ENHANCED_BARRIER` unset = off on AMD/on elsewhere, `1`
  forces on, `0` off; barrier/run counters in the log.
- **`CLANCY_TITLE_PRIORITY_CAP=1`** (1.9.2 a5988698e6): title priorities
  held at above normal, time-critical passes. (In 1.9.3 upstream
  defaults it on for <=12-thread or hybrid CPUs; here it stays opt-in,
  and the measurement PC has 12 threads.)
- **`CLANCY_PAGER_YIELD=1`** (1.9.2 920c68effd): yield after a >16
  pager refusal streak, counter in the admission line.
- **`CLANCY_DRAWN_UNCAPPED_AUTO=1`** (1.9.2 e9ac983+6f42b2): lifts the
  drawn-pipeline cap only with RAM >=23 GiB and card >=11 GiB; an
  explicit `CLANCY_DRAWN_CAP` wins both ways.
- **`CLANCY_D16_BIAS=1`** (1.9.3 87084ed, upstream defaults it on):
  D16 constant depth bias x256 for the D24 host (shadow acne); new blob
  name, kept-list key unchanged. The same piece's secondary sampler bias
  already existed here (`CLANCY_SECONDARY_BIAS`, on).
- **`CLANCY_CARD_WAIT_WATCHDOG=1`** (1.9.3 a317932+52d92aa, upstream
  unconditional): feeds the title watchdog from 5 s to 60 s into a long
  card wait.
- Left out this round, reasons in the report: retire hold (measured
  slower upstream, OFF, 8 GB page faults; our retire differs), AMD heap
  slot and skinning fold (shader translation/epoch, mass retranslation),
  FSR 3 for RX 5000/6000 (not the RX 9070), PS5 Pro profile and launcher
  hints (custom launcher).
- **`CLANCY_MESH_WARM=1` (opt-in, off; upstream 1.9.2 f3a455a053
  defaults it on):** a mesh pipeline a worker makes in play and keeps
  is recorded once on that worker, before publishing, into a list of
  its own that is closed and never executed (one-descriptor heaps, root
  signature, PSO, one-group `DispatchMesh`), so the driver finishes
  the compile there and not in the title thread's first draw (upstream
  saw 0.8 s and 2.9 s frames). Vertex/pixel untouched, title threads
  never involved, runtime-only in the manifest. Without the flag,
  identical to before. No gain claimed without a same-route A/B, no FG.

- **`CLANCY_ASYNC_SAVES=1` (opt-in, off; upstream 1.9.2 bc439701f8
  defaults it on):** save updates written on a thread of ours, one at
  a time in submission order, same staging/flush/rename; the async
  result comes only after the commit, reads/listings/quota/delete wait
  for earlier updates and the process waits at the end. Without a
  writer (or the flag), the submit writes inline as before. Offline
  order/integrity/failure tests. Runtime-only in the manifest. No
  gain claimed without a same-route A/B, no FG.
- `CLANCY_INFLATE=libdeflate` (opt-in, default unchanged `zlib` streaming):
  whole-buffer zlib inflate via libdeflate in the DirectStorage workers,
  adapted from Clancy 1.9.2 (73a4017), falling back to the streaming
  inflate when the decoder refuses, with `=check` comparing both (the
  streaming result is used). Runtime-only, byte-for-byte equality and
  refusal tests. No gain declared without an A/B on the same route.
- `CLANCY_STREAM_LOG=1` (opt-in, off by default): the session watch's
  minute line ends with the streaming figures (pool use/budget and its
  origin, the minute's refusals budget/room, pressure zone 0-3,
  DirectStorage requests of the minute with mean time from Submit,
  texture upgrades a frame), adapted from Clancy 1.9.2 (784fefa) to the
  local counters. One line a minute, no new line; off, nothing counted.


### Vodka v0.7.6 + Vodka RDNA v1.4.1-pre.3/.4: asynchronous logger, thin_wait, demand priority and view log (opt-in)
- Equivalents checked mechanism by mechanism: pipeline::make epoch
  priority, DirectStorage boost/retry/reclaim, batch/job-list detile,
  coalesced copy queue, query chunks, heap upload and audio on fast
  cores already existed in BIGBIG (several on); the 0.7.6 counter-report
  of saturated CPU/late textures argues against touching priority or
  workers without our own counter first.
- `CLANCY_LOG_ASYNC=1` (opt-in, off): formatted log events go to one
  writer thread through a bounded queue (4096 events), off the calling
  (submit/recording) thread; a full queue drops and counts, never
  blocks the caller; if the thread cannot start, the synchronous
  writer is used. Events still queued when the process dies are lost.
- `CLANCY_THIN_WAIT_STATS=1` (opt-in, counters only): the submission
  thin wait (condvar sleep waiting for translation), inline
  translation and external waits, an info line every 5 s; the
  pipeline::make wait already had its counter. Off: no clock is read
  on those paths.
- Vodka RDNA checked (v1.4.0 Navi 48 Fast-FP, pre.1 TLAS lifetime,
  pre.3 demand priority/FG, pre.4 parallel heap pass/stripes/32768
  view log, 16/12 main warm preload by VRAM): stripes (64 locks plus
  modes 1/2), JOIN_EDGES, Navi 48 amdgen, RT holds and the drawn cap
  already existed; parallel heap pass, warm cap and DS yield stayed
  out (invasive / collides with the Clancy port); FG is not FPS.
- `CLANCY_THIN_PRIORITY=demand` (opt-in; default `above`, as before):
  thin translators at normal priority, raised to above-normal only
  while a submission drains or the recording in hand is the one it
  waits on. `CLANCY_VIEW_LOG=<4096..32768>` (default 4096, as
  before): the host-copy change log the heap pass asks; a larger one
  keeps a burst from forcing the scan-every-slot fallback.
- Runtime-only in the warm manifest; no tuning turned on, no fps or
  texture gain claimed without an A/B on the same route, no Frame
  Generation.

### Selective larp-amd amd-4.7.4 check
- Checked mechanism by mechanism against the current code: console mip
  sampling with no extra layer bias (+ double-count WARN), budgeted
  `pipeline_wait` with repeat/counters, ray-walking shaders replaced
  by host ray queries (sites + replacements), audio on dedicated
  threads (+ `CLANCY_AUDIO_PROBE`) and `wave_lanes=32` shadows
  (lane-pair/wave-wide rules + `CLANCY_HOST_WAVE`) already existed;
  none of it was redone.
- The one new piece: `CS_DistanceWindowEmissivesCulling` joins the
  `CLANCY_CULL_FIRST` chain (already on, runtime-only): full pipeline
  wait and exemption from `CLANCY_SKIP_PIPELINES`, against lit windows
  flickering on stale counts. Docs for `CLANCY_CULL_FIRST` and
  `CLANCY_HOST_WAVE`/`CLANCY_HOST_MAX_WAVE` added.
- No tuning turned on, no gain claimed without a same-route benchmark.

## V3.11 - Zer0/larp-amd mining: equivalents checked, opt-in probes
- Checked mechanism by mechanism: DRED, residency priorities, fed GPU
  upload (GPU_UPLOAD/ReBAR confirmed), texheap and perf_flags already
  existed in BIGBIG, several on by default. Async resident and allocator
  fast search are the only real ports, gated on measurement.
- `CLANCY_RESIDENCY_PROBE=1` (opt-in, counters only): committed read-only
  creations timed plus tier counts every 30 s. Async-resident gate:
  >= 0.5 ms/frame median while driving.
- `CLANCY_TEXHEAP_PROBE=1` (opt-in, counters only): D3D12MA placement
  time plus free space trapped in heaps every 30 s. Fast-search gate.
- `minezer0-ab.ps1` ladder: baseline pins DRED=1/residency=1; cells
  dred-off, residency-off/probe, texheap-probe/16, heap-coalesce-off,
  fed-off, card-times, one factor at a time with restore.
- No tuning switched on, no gain claimed without a same-route benchmark.

## V3.10 - FPS guardrails and probes (all opt-in, no tuning switched on)
- **Mip bias (guardrail, no default change):** there was no extra layer
  bias to remove -- the title already sums the upscaler bias (word 12)
  and `CLANCY_MIP_BIAS` stays off. New: a one-time WARN when
  `CLANCY_MIP_BIAS=auto`/`auto-soft` runs with `CLANCY_SECONDARY_BIAS`
  on (double counting under `auto`), naming the cells that mean
  something. Static samplers/root signatures untouched.
- **`CLANCY_PIPELINE_WAIT_REPEAT=1` (opt-in, off):** with
  `CLANCY_PIPELINE_WAIT_MS`, a recurring graphics pipeline (asked for in
  an earlier frame) may lose to the budget again, up to 30 drops or 30
  frames since the first; then the full wait returns. Lasting, cull and
  quad pipelines unchanged. Counters in the log (drops, repeats, caps,
  budgeted wait spent). Without the flag, behaviour is identical.
  Runtime-only in the manifest; editing `make.rs` cools the manifest
  once (the first start after the build is warmup, not a measurement).
- **`CLANCY_AUDIO_PROBE=1` (opt-in, counters only):** APU decoder
  latency/queue (already off the mixer, on by default), XMA pump and
  DSP convolution us/submit, with a summary line every 5 s. Off: no
  clock is read on those paths. No thread or priority changes.
- **HEAP_AHEAD not implemented (honesty):** the buffer-views pass is
  already incremental, once per frame; the gate is mean `picked_ms`
  under 0.5 ms/frame. That number existed at debug and never reached
  the play log -- now info with three decimals. No dead flag; a shadow
  probe only if the number says so.
- **A/B ladder prepared** (`fps310-ab.ps1`, one factor at a time, with
  restore): baseline regenerated from the active config changing only
  measurement keys, mip, pipeline_wait 8/4/repeat, audio probe/XMA2,
  the V3.8 urgency flags and the existing CPU/GPU/shader ladder.
  Criterion: median -0.5 ms or p95/1% -2 ms, no frame generation, same
  route.
- No fps/texture gain claimed without a same-route benchmark.

## V3.9 ? V3.8 crash fix (joinwake/stack)
- **V3.8 crash fixed (symbolized root cause):** the game always fell
  leaving the pipeline hold (`0xc0000005` at `BigBig.exe+0x8e68cc` =
  `joinwake::ended+0x4c`, `movaps` on a misaligned stack). The join-end
  hook sits mid-`TaskGraph_WaitAndReset`, where the prologue has
  already aligned `rsp`; the `callhook` entry thunk assumed a function
  entry and called `ended` with the stack off by 8 bytes. The open-join
  stack copy (larger in V3.8) was the first aligned SSE spill to fault.
  Fix: new `callhook::hook_mid` (0x80 frame) for a mid-function site
  with aligned `rsp`, used at the join end, with a regression test.
  `CLANCY_JOINWAKE=report` did NOT avoid the crash (the hook is placed
  in report mode too); only `off`/`0` did.
- No fps/texture gain claimed without a same-route benchmark.

## V3.8 — fixtex: nested joinwake, texture urgency, honest kept
- **Nested joinwake (fix):** V3.7 woke only the outermost join;
  with the main thread inside another join (100% of measured
  time) the wake was inert. Now any depth wakes on the new delta
  since the chain last asked (watermark), with new counters
  (depth, fresh/growth/decay delta, stale suspect) and the MUST
  BE ZERO counters intact. Rollback: `CLANCY_JOINWAKE=report`.
- **Instrumentation (counters only):** `CLANCY_TEX_AGE=1` gains
  stages (subs/frame, cap/budget deferrals in both drains, age
  in submissions, HELD by reason, flips, retry) and
  `CLANCY_DS_STATS=1` gains stage ages (enqueue->submit,
  submit->start by class x destination x tier, landing
  wait/duration, census behind the fronts, HoL idle). No fake
  per-texture join: two planes, correlated by time window on the
  same route.
- **Texture urgency (opt-in, off):** a handle's first copy (a
  placeholder on screen) is tier 0 and may jump queues only
  between fronts -- never inside a lane -- behind
  `CLANCY_DS_TEX_PRIO=1` (50 ms normalized age boost + bypass),
  `CLANCY_LANDING_PRIO=1` (landing by tier + 96 MiB byte cap)
  and `CLANCY_TEXEVENTS_PRIO=1` (tiered drain, forced head).
  One factor at a time in A/B before any preset.
- **Placeholder retry (opt-in):** `CLANCY_HOSTED_RETRY=1`: a
  texture that failed to be made retries with backoff
  (30->480 frames, 6 attempts) and its whole mip group waits
  instead of dropping its bytes. Off: permanent, as before.
- **Drain carry-over (opt-in):** `CLANCY_DRAIN_CARRY=1`: cap and
  budget become a per-frame allowance shared by both drains
  (2x refill, real debit, debt forgiven next frame; progress
  guaranteed).
- **Honest kept (fix):** `CLANCY_KEPT_MIPS_MB` is a real ceiling:
  `CLANCY_KEPT_AUTO` no longer raises an explicit cap (measured
  V3.7: cap 2048 + auto kept 2,815 MB under a 3,328 MB effective
  ceiling). Presets remove a manual `KEPT_AUTO` in the diff and
  manage `CLANCY_VRAM_GOVERNOR=shadow`; drops prefer releasable
  textures (pinned drops are counted, not faked as freed);
  governor: `=1` is shadow (was silent enforce), enforce is
  `=2`/`enforce`, proportional by zone with streak/cooldown,
  shadow logs what it would shed. Launcher recommendation:
  upgrades 10 at every tier (20 flooded the DirectStorage queue).
- Linear `slot_counts` (was quadratic in the drain) with the cap
  applied only at the end (fixes 10-1=7 to 8).
- No fps/texture gain claimed without a benchmark on the same
  route, without Frame Generation. V3 is not closed without the
  driving test.

## V3.7 — Neon live: zlib-store out, joinwake on, honest stats
- **DirectStorage (measured P0):** `CLANCY_ZLIB_STORE=1` left the
  presets and the config (presets remove a manual copy in the
  diff): 93-97% of requests are zlib (mesh/terrain/animation) and
  the store cost 2.3-4.4 ms/request against 0.53-0.57 ms of
  read+inflate, queueing 656 ms to 2.28 s. The store stays for
  BCPack (textures).
- **Joinwake (measured P0):** `CLANCY_JOINWAKE=report` proved
  2,600-3,777 main-thread stalls per 30 s with the MUST BE ZERO
  counters at 0; presets and config promote it to `=1`.
- **Detile batch:** `CLANCY_DETILE_BATCH_STATE=1` +
  `CLANCY_DETILE_BATCH_SMALL=1` in the active config/V37 profile
  and the turbo preset (experimental), against landing pressure
  and 2.4-5.0 ms on-GPU; non-experimental presets get no unmeasured
  flag. Drain stays 12 MiB (8 only in A/B if on-GPU > 2 ms).
- **Stats (V3.6 bug):** phase time was thread-local while
  `finished` moved to the landing pool: texture time leaked into
  the next plain request and RUNNING mixed I/O + landing. `Spent`
  now travels with the job, and saturation separates io / landing
  queued (peak/cap 64, full-queue fallbacks) / landing running.
- No fps gain claimed without a same-route benchmark.

## V3.6 — Neon forensic: texture/render/animation (DirectStorage + drain)
- **DirectStorage (P0):** workers 4 below-normal → 6 at normal
  priority on ≤12-thread CPUs (the one queue feeding textures,
  geometry and animation was starving behind title threads);
  age ceiling `CLANCY_DS_AGE_BOOST_MS` defaults to 200 ms
  (`=0` opts out); detile (`mips::landed`) moved off the I/O
  workers to a dedicated landing pool (2 workers, bounded queue
  of 64, inline fallback; `CLANCY_DSTORAGE_LANDED_WORKERS=0` is
  the kill-switch), status still only after landing.
- **Texture priority (P0):** a brand-new texture parked in HELD
  now counts as visible by its expected address (it counted
  invisible, and refills of on-screen textures jumped it);
  `ready`/refill now means "the handle already showed something
  before this change", not the new texture's state — deadline
  and boost stop inverting.
- **Drain/config (layer 1):** presets and config with drain
  12 MiB/4 ms + deadline (no smallest-first), upgrades 10,
  early threads 4, explicit workers/age; presets remove a
  manual `CLANCY_DRAIN_PRIO` in the diff.
- **Memory (P1/P2):** kept ceiling quantized to 64 MiB blocks
  with a deadband (no more log spam under the MIPS lock);
  governor only goes red on spill with use ≥90% of budget
  (normal Windows spill is no longer permanently red);
  `GEOMETRY_WHOLE` decides once from the adapter's dedicated
  VRAM (≥12 GiB) and latches — it no longer disarms mid-session
  when the DXGI budget falls.
- No fps gain claimed without a same-route benchmark.

## V3.5 — Big patch: Neon audit + GPT + vodkas (bugs fixed, tuning as A/B)
- **Streaming (STR-01):** a capped drain no longer holds every
  mirror/remake/unbind behind one deferred upload: only the
  deferred texture's own slots wait (dependency by address;
  unknown stays fail-closed). `CLANCY_DRAIN_HOL_FIX=0` rolls back.
- **VRAM (MEM-01/STR-04):** pressure governor
  `CLANCY_VRAM_GOVERNOR` (shadow by default: logs the
  85/92/97% zone + shared spill >512 MB, acts on nothing; `=1`
  enforce opt-in sheds kept textures in the red zone, capped at
  256 MB per look); the kept ceiling log names the effective
  limit, not only the cap.
- **CPU (CPU-01/09/10, BUG-01/03, PAC-01):** DirectStorage
  workers capped at 4 on ≤12-thread CPUs and presets no longer
  force `CLANCY_DSTORAGE_PRIORITY=normal` (below-normal again);
  a present waits up to 2 ms before forcing a ValueWait;
  bottom-of-pipe writes wake address waiters (fence timeout
  1→5 ms); no `Sleep(0)` on a late frame; `DEFER_LISTS=auto`
  got its missing callsite; the waitable swap chain only turns
  off after 3 consecutive timeouts.
- **Injectors (CFG-01):** MFG Unlocker does not load on a
  non-NVIDIA card or with mods off
  (`CLANCY_MFG_UNLOCKER_FORCE=1` overrides); built-in is
  Ada/Blackwell only.
- **Telemetry (TEL-01):** CSV schema fixed (+10 pool columns),
  process-memory syscall every 15 presents, new trailing columns
  `preparing_us,on_gpu_us,gpu_busy_pct`.
- **Hygiene:** `CLANCY_RT_NO_HITS` in the launcher's shader
  identity (CFG-02), `[profile.dist]` fat LTO/cgu=1 with
  panic=unwind (DEP-01, build A/B), dead dependency removed,
  `try_update`, EcoQoS logged (vodka), submit HashSet reused.
- **Not piled on:** async compute, shader opt/F16/fast-fp/
  host-float/promote, made-ready/coalesce/thin-demand, mimalloc,
  alias share, stream_budget and the rest of the ladder are
  one-factor A/Bs. Sampler Feedback, DirectStorage 1.4/Zstd and
  PSDB do not plug into the Xbox asset — recorded with reasons,
  no promises.
- No fps gain claimed: NOT QUANTIFIABLE WITHOUT A BENCHMARK
  (same route, no FG/vsync, metrics on). Credits: Neon audit,
  GPT research, vodka 0.7.4/RDNA, Clancy and chain (NOTICE).

## V3.4 — Overnight big patch: descriptor, expected-texture boost, copy trim, DirectStorage age and LICM probe
- **Descriptor (V3.2 crash fix):** a dynamic-slot refusal now does
  one reclaim + retry per frame (try_lock settle, 2 ms bounded
  poll), a circuit breaker after 64 refusals/frame, and a log line
  with `used/free/largest_run/kind/retire_pending/fence_lag`.
  `CLANCY_DYNAMIC_RECLAIM=0` opts out (fix on by default,
  runtime-only).
- **Expected-texture boost (opt-in):** `CLANCY_MIPS_EXPECTED_BOOST=1`
  (needs `CLANCY_MIPS_DRAIN=1`): visible placeholder > visible
  refill > invisible first copy > rest, live-slot tie-break
  (capped at 8) and 32-frame age escalation; orders recording even
  uncapped. Mangrove/VIr idea, reimplemented. Default OFF.
- **Copy trim (opt-in):** `CLANCY_COPY_TRIM=1`: copy-queue copies
  planned as disjoint segments (each byte written once by its last
  copy), collapsing partial overlap into one run with no barrier;
  fail-closed to the old planner on aliasing/empty spans/segment
  explosion. larp-amd-enhanced idea. Default OFF.
- **DirectStorage (vodka 0.7.4):** `CLANCY_DS_STATS=1` now shows the
  oldest still-waiting request age per class (the censored half);
  `CLANCY_DS_AGE_BOOST_MS=250` (opt-in) caps waiting age: a front
  past the ceiling wins the next start. Default OFF. EcoQoS-off and
  priority guardrails already existed; texevents sharding and CRC
  skipping rejected without a counter proving the cost.
- **Shader:** LICM bit `65536` is a probe (`CLANCY_SHADER_OPT=76031`):
  it counts pure loop-invariant chains in natural loops
  (`licm_candidates` in the translation summary) and moves nothing
  — identical DXIL; the moving pass only lands if the probe shows
  candidates in hot programs. Selective Wave32 already existed
  (`CLANCY_WAVE32_PROGRAMS=<hash16>,...`, compute only declares
  WaveSize) and joins the A/B ladder. Default stays 10495.
- No fps gain claimed: everything is a one-factor A/B, same route,
  no Frame Generation/vsync, metrics on. Idea credits: vodka,
  Mangrove/VIr and larp-amd-enhanced (GPL, NOTICE preserved).

## V3.3 — Integral-audit items (Claude): safe detile, opt-in adaptive drain, heap TTL and proofs
- **GPU detile:** the detile pipeline description takes the root
  signature by clone with a balanced manual drop (no
  `transmute_copy`, no reference leaked into the `ManuallyDrop`); the
  scratch-pool lock recovers from poison with a log warning and the
  creating counter clamped (a panic under the lock no longer refuses
  arenas forever); `Prepared`'s lifetime is documented end to end
  (segment held by the Arc, `buffers`/`gpu_holds` retain the raw
  upload and arena through submission — no fence in `Drop`).
- **Adaptive drain (opt-in):** `CLANCY_DRAIN_CAP_ADAPTIVE=1`, with the
  `CLANCY_DRAIN_CAP_MB` base cap, follows the drain's measured read
  time (EMA): a fast drain takes twice the cap, a slow one half,
  clamped to 1–16 MiB. Runtime-only (an A/B does not cool the
  manifest). Default OFF; gain NOT QUANTIFIABLE WITHOUT BENCHMARK.
- **Retained heaps:** the retained upload heaps' idle TTL (already
  10 s plus an immediate trim under pressure) is now tunable:
  `CLANCY_UPLOAD_HEAP_TTL_MS` (default 10000, runtime-only).
- **Proofs that already held, now tested:** the shader-replacement
  identity hashes every file's bytes (recompiling in place changes
  the manifest identity), proven by a new test.
- **A/Bs prepared, nothing switched on blind:** `CLANCY_KEPT_LRU2=1`,
  `CLANCY_SHADER_OPT=15615` (default + IDIOMS + WIDE; needs Prepare
  shaders and measuring the second launch) and the adaptive drain are
  one-factor A/Bs, same route, without Frame Generation/vsync,
  metrics on. No fps gain claimed.
## V3.2 — Full V3 audit fix: canonical cache, NO_LIVE_QUADS on AMD, sanitized RT, streaming and launcher
- **First launch (read this):** on AMD, `CLANCY_NO_LIVE_QUADS` now
  takes the 5 known programs by default and the translator sources
  changed: the first launch compiles pipelines cold (it can take many
  minutes). Use **Prepare shaders** in the launcher before playing or
  measuring. Behaviour rollback: `CLANCY_NO_LIVE_QUADS=0` in extra
  (back to the fast form that faulted; it does not restore the old
  cache identity).
- **Cache/manifest:** the canonical key covers every translator switch
  (+ `HOST_FLOAT`/`NO_LIVE_QUADS`/`RT_NO_HITS`): a default, explicit
  off or synonym value no longer cools translations or the manifest;
  the manifest `blob_env` uses the same canonical form for every
  `CLANCY_*`. Resolution, upscaler, frame generation, HDR and texture
  detail are now runtime-only in the manifest (changing them no longer
  cools it; the reclassification can cool it once in this update).
- **RT (selective Clancy 1.9.1 pieces):** a ray with infinite/NaN
  origin or direction, or a zero direction, does not trace (it
  misses); a TLAS instance with an invalid/flattened transform is
  masked; `CLANCY_RT_NO_HITS=1` is an opt-in diagnostic (wrong image
  on purpose, to isolate AMD interior device-removed faults).
- **Streaming/workers:** the mip drain completes later groups of a
  handle when cap/budget allow (no starvation); recording threads
  default to 5 on CPUs up to 12 threads (the title's async compute
  stays on; `CLANCY_SUBRENDER_WORKERS=8` restores the old default);
  opt-in `CLANCY_KEPT_AUTO=1` raises the kept-mips cap to ~3.1–4 GiB
  on a 16 GB card; poolheap drops old heaps when no layout serves
  (graphics-option changes); DirectStorage retries for ~6 s and names
  the file in the error.
- **Launcher:** presets merge with a diff and Undo (manual flags are
  no longer destroyed; Default = 24-flag baseline, Streaming =
  baseline + drain/visible-prio, Turbo labelled experimental, no
  `DRED=0`); shader-identity change is warned before applying/playing;
  `--play` honours the same guards as the PLAY button; the build tree
  and packager find `bigbig-game`/`bigbig-launcher`, refuse stale or
  swapped exes (PE subsystem) and pair zip+sha256.
- **Honest note:** no fps gain claimed. Proof is still the same-route
  A/B, without Frame Generation and without vsync, with car, terrain
  and pedestrian textures checked while driving — pending.
  `CLANCY_HEAP_AHEAD` was not implemented (mapped; it needs its own
  lifetime design).
## V3.1 — P0 pipeline compiler fix (`strict_fp_insts`), hardening and V3 audit fixes
- **P0 Fix (`clancy-shader`):** fixed `index out of bounds` panic in `strict_fp_insts()` (`bitcode.rs`) that killed all 8 `clancy-pipelines-*` worker threads when `CLANCY_FAST_FP` ran after `drop_unused_functions()`.
- **Reliability & safety:** added RAII `ReadingGuard` + `catch_unwind` on `clancy-textures` (`texevents.rs`) preventing drain deadlock after a late-read panic; RAII guard in `without_promote_bindings()` (`emit/mod.rs`); empty `CLANCY_F16_NATIVE=` now resolves to `Off`.
- **Shader cache & warm manifest:** canonical switch normalization (`key::canonical_switch_value`) stops explicit defaults/off/`report`/synonyms from cooling ~88k pipelines; added `CLANCY_D3D12_DRED`, `CLANCY_ALLOCATOR`, `CLANCY_FG_BACKEND`, and `CLANCY_UPSCALER_SCALE` to `RUNTIME_ONLY`.
- **Streaming & observability:** fixed uncapped `mips::take()` so 2nd+ groups per handle are never withheld without cap/budget; added startup `INFO`/`WARN` lines (`no_live_quads`, `shader_opt`, `f16_native`, `promote_bindings`, inactive `VISIBLE_PRIO` / `COPY_QUEUE` warnings) and post-hold `INFO` summary (`promote_summary`, `scan_rewrites`, `f16_native_summary`).
- **Launcher & packaging:** removed `CLANCY_D3D12_DRED=0` and inactive `CLANCY_MIPS_VISIBLE_PRIO` from presets; explicit `extra` replacement warning across all 11 languages; added `BIGBIG.exe --play`; eliminated Windows NTFS binary name collision (`bigbig-game` / `bigbig-launcher`) plus SHA-256 mismatch check in `bigbig-package.ps1`.
- **Measurement note:** V3.1 fixes the compilation stall and structural audit findings; same-route world A/B (1 factor at a time, `metrics=on`, no FG/VSync) on the RX 9070 remains pending to validate runtime gains.

## V3.0 — BIGBIG V3 (Sprints 1–4 complete, A/B comparator and whitelist packager)
- Texture streaming (Sprint 1): `CLANCY_MIPS_COPY_QUEUE=1` (3-phase copy-queue mip uploads, fail-closed), `CLANCY_KEPT_LRU2=1` (two-segment kept mip cache), `CLANCY_DETILE_BATCH_SMALL=1` (GPU batched small detile), and `CLANCY_MIPS_VISIBLE_PRIO=1` (prioritizes mip groups whose handle holds an active visible slot in `texevents`, preserving FIFO head progress). All opt-in (`default OFF`), `RUNTIME_ONLY` in the warm manifest.
- Promote bindings (Sprint 2): `CLANCY_PROMOTE_BINDINGS=1` promotes static constant CBV/SRV reads to `space2` root descriptors within the 64-DWORD budget, isolated in `LATER_SWITCHES` (unchanged hash when off).
- RDNA 4 / Wave64 shader IR (Sprint 3): Wave64-safe `INTERVAL_SCAN=32768` bit (default `ALL = 10495` preserved) and opt-in `CLANCY_F16_NATIVE=report|1` respecting `strict_fp_insts`.
- Frame pacing, launcher & release (Sprint 4): opt-in `CLANCY_WAITABLE_SWAPCHAIN=1` + `CLANCY_WAITABLE_LATENCY=<1..4>` with `waitable_wait_ms` CSV metric; `cache_clean_rx` guard on PLAY and window close; built-in quality-preserving engine presets (`Default`, `Fast Streaming (16 GB)`, `Turbo RDNA 4 / V3`); in-launcher `metrics-*.csv` A/B comparator in Support across all 11 languages; `perf_flags::env_flag` duplicate-prefix fix; fail-closed whitelist packager `tools/bigbig-package.ps1` + `.sha256`.
- Measurement: advanced optimizations stay behind opt-in flags for clean same-route A/B testing (2560×1440, full quality, no Frame Generation, no VSync).

## V2.28 — V3 candidate (not V3.0 yet): promote reads the root descriptor, launcher and metrics-ab
- Promote bindings: with `CLANCY_PROMOTE_BINDINGS=1`, emit now reads
  fixed-read constant candidates through the `space2` root SRV
  descriptor, all-or-nothing decision within the 64-DWORD budget,
  legacy variant when the set does not fit, and an isolated
  translation cache (`promote_read=1`). Default OFF; with the flag
  off the legacy translation is unchanged. Hardware/debug proof and
  the A/B still decide adoption.
- Launcher: a single backslash in 3 texts × 11 languages no longer
  vanishes in unescape (e.g. `C:\Jogos`); a folder named `X.ini`
  no longer shows up as a configuration profile.
- `metrics-ab` comparator: NaN/inf no longer poisons median/JSON,
  invalid draws do not break it, exact `trim_frames`, validated
  `--ab` phases and per-phase dropped counts.
- Tests already green on the isolated `v30-int` integration: gpu
  840, hle 500, launcher 112, net 7, shader 221 + smaller suites,
  metrics-ab 11/11, 0 failures.
- No fps gain claimed without a same-route A/B without Frame
  Generation and Diego's driving test with car/terrain/pedestrian
  textures fixed. Not V3.0 yet.

## V2.27 — V3 candidate (not V3.0 yet): 4 sprints integrated, all opt-in OFF
- Streaming: `CLANCY_KEPT_LRU2=1` (two-segment kept mips), `CLANCY_DETILE_BATCH_SMALL=1`
  (small mips batched on the GPU) and `CLANCY_MIPS_COPY_QUEUE=1` (eligible mip
  uploads on the copy queue in 3 phases, 1 MiB gate, fail-closed; with
  `CLANCY_MIPS_PARTITION` on it only counts). Default OFF, runtime-only.
- Promote bindings: `CLANCY_PROMOTE_BINDINGS=1` declares constant CBV/SRV
  candidates, 64-DWORD budget and root-descriptor parameters; DXIL still
  reads through the heap (instrumentation, no gain claimed). Default OFF.
- RDNA4 shader: Wave64 `INTERVAL_SCAN=32768` bit (`CLANCY_SHADER_OPT=43263`)
  and `CLANCY_F16_NATIVE=report|1`, default OFF, strict cone preserved.
- Pacing/launcher: opt-in `CLANCY_WAITABLE_SWAPCHAIN=1` OFF, launcher
  configuration profiles (11 languages), metrics A/B comparator and
  whitelist packaging.
- No fps gain claimed without a same-route A/B without Frame Generation and
  the driving test. Not V3.0 yet.

## V2.26 — opt-in sharpness, larger early cap and Clancy 1.8.6 parity
- Texture: opt-in `CLANCY_MIP_BIAS` (default OFF; `auto`, `auto-soft` or a
  number) adjusts dynamic sampler LOD bias under FSR, preserving comparison,
  reduction, flat LOD and point samplers. Configurable `CLANCY_EARLY_MOST`
  (512-8192; default 4096 with `CLANCY_EARLY_AT_CREATION=1`, else 2048).
- Clancy 1.8.6 parity: `CLANCY_INDIRECT_PARTS` (fdd6c9d+a0f12ef, parts follow
  output size; still 2 at 2560x1440), `CLANCY_COPY_SLAB=0` (270aaa6, VRAM
  escape hatch) and the old driver-cache cleaner under SUPPORT (e358df3,
  old folders only, with confirmation and refusal while the game runs;
  11 languages).
- Quick fix: duplicate `#[test]` removed; `.gitignore` covers RTX artifacts.
- No fps gain claimed without a same-route A/B without Frame Generation.
  Not V3 yet.

## V2.25 — Neon patch (5 bugs) + texture streaming on
- Shader: WIDE only merges 4-byte-aligned loads with a no-wraparound
  proof, loop Phis coalesce, IDIOMS respects the strict cone under
  FAST_FP and `CLANCY_FAST_FP=graphics` is accepted (compute shielded).
- Texture: MIPS_DRAIN x MIPS_PARTITION batches GpuUpload across
  handles again, gpu_holds only with a destination, Map with a {0,0}
  range, nested joinwake does not wake, thin handoff respects its
  bound, the detile gate key includes tail. Kept mips scale
  automatically on 16 GiB cards (1536-2048 MiB instead of the 512
  ceiling) and `CLANCY_DSTORAGE_PRIORITY=normal` lifts decompression
  workers out of below-normal when asked.
- Launcher/net: the updater only reads URLs from the `assets` array,
  pre-release beta1 < beta2 < final, PLAY/close guards cover every
  writing task, Prepare shaders writes the INIs first, atomic options,
  donors API fallback and SHA-pinned checkout; an orphaned helper from
  an earlier launcher no longer says "game is open" (command line).
- No fps gain claimed without a same-route A/B without Frame
  Generation. Not V3 yet.

## V2.24 — "game is open" with no game fixed, thin/early knobs and DEDUP_BARRIERS
- Launcher: one pure classifier decides who is the game in both
  detectors — our own pid and a registered helper (`prepare-pipelines`)
  never count, a second launcher of the same file does not count even
  across case/`\\?\` differences, a recycled pid running another
  program and an already-gone process are ignored, and an unreadable
  image still counts (the update's safe side). The "close the game" /
  "already open" messages now name the detected pid and path, and
  ending the game revalidates each pid first (a recycled pid is never
  terminated).
- CPU: `CLANCY_DEFER_LISTS=auto` really works now (it used to fall
  through to off in silence); `CLANCY_THIN_THREADS` alias (legacy
  `LARP_THIN_THREADS` still works), `CLANCY_THIN_CHUNK=<128..4096>`
  with the same 384 default as before; thin knobs, `LARP_THIN_*` and
  `CLANCY_TEXTURE_AT_CACHE` registered runtime-only in the warm
  manifest (an A/B does not cool the pipelines) and the missing
  variables documented. With nothing new set, behaviour is identical.
- Texture/shader: `CLANCY_EARLY_THREADS=<1..8>` (default 2, inert
  without `CLANCY_EARLY_TEXTURES`); DEDUP_BARRIERS=16384 pass ported
  from the reference (redundant `dx.op.barrier` calls collapse within a
  block, never across a memory op), OUT of the default — A/B
  `CLANCY_SHADER_OPT=26879` against `10495`, second run of each side.
  RAW_READS not ported in this version (one pass per A/B); the zlib
  store already existed (`CLANCY_ZLIB_STORE=1`, opt-in) and was only
  documented.
- Tests: launcher 99, shader 230, gpu 807 and hle dstorage 44 green.
- No fps gain claimed: A/B one flag at a time, same route, without
  Frame Generation. Not V3: textures still have to prove it driving.

## V2.23 \u2014 100% of the Neon audit: IDIOMS, WIDE, made_ready and real progress
- Shader: IDIOMS=1024 pass ported (native bitfield, countbits, uniform
  broadcast, float joins, quad derivatives with whole_quad;
  keep_first_lane preserved, sNaN blocks the join) and WIDE=4096 with
  only contiguous raw-load coalesce/narrow \u2014 the Wave32 cooperative
  scan was deliberately excluded (it wastes VMEM in Wave64 on the
  RX 9070). Both bits stay OUT of the default: A/B via
  `CLANCY_SHADER_OPT=11519` (IDIOMS), `14591` (WIDE) or `15615` (both)
  against `10495`, second run of each side.
- `CLANCY_HOST_FLOAT=1` enables `host_float_bits=0b111` on AMD
  independently of `CLANCY_FAST_FP`; FAST_FP is graphics-only now \u2014
  compute never gets the writer's `0x1f` flags.
- GPU: `CLANCY_OPT_MADE_READY=1` (default OFF) removes the stripe lock
  from the ready-descriptor draw path (AtomicU64, Release publish/zero
  audited on every slot mutation); `CLANCY_OPT_SUBMIT_COALESCE=1`
  (default OFF) merges the 6 graphics-queue pre-sends into one
  ExecuteCommandLists in the same order; `execute_late` drops
  `submitted.lock` before `relay_wait`. `CLANCY_POOL_ZEROS` verified
  with no gaps (flag, RUNTIME_ONLY, counter only when it really zeroes).
- Launcher: Prepare shaders with real progress \u2014 phase
  (starting/compiling/saving), done/total (%) from the real pipeline
  queue, progress bar, cancel that wins the race, closing the window
  while preparing cancels instead of orphaning the child, and exit 0
  without `done` is a visible error, not fake success. 6 new keys in
  all 11 languages.
- Tests: clancy-shader 229, clancy-gpu 805 and launcher 98 green.
- No fps gain claimed: A/B one flag at a time, same route, no Frame
  Generation. Not V3: texture still has to prove itself driving.

## V2.22 — Neon audit by phases, Prepare shaders and DOM_LOADS
- Phase 1 integrity: updater host pinning (only assets under
  `github.com/bignubinho/BigBig/releases/download/<tag>/`), ZipSlip/symlink
  pre-check on tar, fail-closed asset parser (no zip/sha256 fallback to
  another asset), PLAY/update guards and CancelClose during the swap,
  complete UTF-16 handling, `.old` tidy/rollback, 10 vars in manifest
  RUNTIME_ONLY/PLACES, honest hitch attribution, complete BLAKE3 detile
  gate key, 4/8 GiB commit hysteresis, upload-heap trim under low commit.
- Prepare shaders right in the launcher (HOME): pipeline/shader prewarm
  without launching the game, with done/total progress and cancel;
  reuses the warm manifest and existing workers.
- Phase 2 textures, default-OFF flags for one-at-a-time A/B:
  `CLANCY_EARLY_AT_CREATION`, `CLANCY_DETILE_TILE8` ([numthreads(8,8,1)]),
  `CLANCY_MIPS_PARTITION` (GpuUpload→Upload→Copy→Shows) and
  `CLANCY_MIPS_DRAIN` (cap/budget/EDF/TEX_AGE on mips too, atomic per
  handle). All in RUNTIME_ONLY.
- Phase 3 CPU/GPU: subrender>5 × async-compute conflict warning (default
  unchanged), TLS stack in joinwake (nested becomes diagnostic,
  overflow/unmatched in MUST BE ZERO), `CLANCY_POOL_ZEROS` ported from
  Clancy 1.8.4, case-insensitive launcher parser, streamline fg_backend
  blocked on AMD, case-insensitive `CLANCY_OWNED`, offline supporters cache.
- Shader: DOM_LOADS=8192 IR optimiser pass (ALL=10495; A/B
  `CLANCY_SHADER_OPT=2303` vs `10495`, second run of each side) and
  `CLANCY_FAST_FP` in LATER_SWITCHES. IDIOMS/WIDE stay one per version.
  First launch may prewarm once.
- Cargo tests green: launcher, net, shader, hle and gpu. No fps gain
  claimed without a same-route driving A/B. Not V3.

## V2.21 \u2014 honest measurement, a race-free launcher and guided radio
- `CLANCY_DSTORAGE_CACHE_CHECK` was dead in release builds (it required
  the `diagnostics` feature): the `CLANCY_FAST_BCPACK` equality gate never
  ran and `checked/different=0` proved nothing. It now lives in release
  behind the flag, off by default, logging when enabled. Valid in-game
  gate: `CLANCY_FAST_BCPACK=1` + `CLANCY_DSTORAGE_CACHE_CHECK=1` requiring
  `checked > 0, different = 0`.
- DirectStorage knobs (`STAGING_MB`, `SIDE_BY_SIDE`, `FILE_READS`,
  `CACHE_GB`, `CACHE_CHECK`) and `CLANCY_KEPT_CHECK` joined
  `RUNTIME_ONLY`: toggling them in an A/B no longer cools the warm
  manifest.
- The `HOST_WRITTEN_AT` diagnostic map (lock + O(n) sweep per release,
  only for a debug log) is out of release builds.
- Launcher: clicking PLAY now blocks during update installation just
  like Enter (close-on-play could kill the swap midway before);
  `set_ini_values` reads UTF-16 like F10, never wipes an unreadable file
  and no longer panics on accented keys.
- Guided Spotify/YouTube Music radio in GAME & MOD: official Download
  VISE / ViceHook / YTMDesktop buttons and the full install order (game
  closed, loader, the mod installer picking loader and source,
  YTMDesktop logged in on a separate inaudible output, "Load mods" on,
  tune YT Music Radio on the WKTT slot). Nothing bundled or downloaded
  by BIGBIG; every installer is the official one with its own backup.
  The mod is not yet validated on BIGBIG: test it and A/B the same route.
- Tests: launcher 86, clancy-gpu 783 and clancy-hle 497 green (one hle
  timing failure on the first run passed isolated and in the full suite).
- Not V3 yet: texture still has to prove itself in the driving test.

## V2.20 \u2014 fast BCPack, demand priority and a DirectStorage counter
- Three new flags, **off by default** and runtime-only in the manifest
  (toggling cools neither cache, manifest nor store). No in-game gain
  claimed: nothing has been measured driving yet, the A/B decides.
  - `CLANCY_FAST_BCPACK=1`: BCPack decoder from the `fast-bcpack` 0.2.0
    crate (MIT OR Apache-2.0, credited in NOTICE; audited: no build.rs,
    no runtime dependency) in clancy-hle only, with scalar fallback and
    `old_bc7` preserved. `bcpack.rs`, the store and its keys are
    untouched: the texture cache does not empty. Synthetic bench on the
    Ryzen 5 5600: byte equality across formats/sizes and 3.72\u00d7 aggregate
    at 4 MiB (BC7 3.40\u00d7). Equality on real payloads is the in-game gate
    `CLANCY_FAST_BCPACK=1` + `CLANCY_DSTORAGE_CACHE_CHECK=1` with
    `different = 0`. Bench finding: the scalar decoder refuses about
    1 in 11 synthetic streams the fast one accepts; where both decode,
    the bytes always matched.
  - `CLANCY_THIN_DEMAND=1`: enables the thin-list demand machinery that
    already existed but was unreachable from the extra-variables field,
    with an 8-bypass anti-starvation bound and seniority-preserving
    handoff. No priority raise, no waking title workers.
  - `CLANCY_DS_STATS=1`: DirectStorage saturation counter, counting only
    (full queue blocking the title, staging peak, HoL bypasses, running
    vs workers). No new worker without a number.
  - How to test, one factor at a time on the same route, second run of
    each side: baseline \u2192 THIN_DEMAND only \u2192 FAST_BCPACK only (read
    Unpack/miss) \u2192 DS_STATS just to read saturation. Rollback: remove
    the flag from the extra-variables field, no new build.
- Tests: launcher 85, clancy-gpu 783 and clancy-hle 497 green; ignored
  BCPack bench green (equality + speed gates).
- Not V3 yet: texture still has to prove itself in the driving test.

## V2.19 — deadline texture queue, measurement pre-flight and optional Spotify
- Four new flags, **off by default** and runtime-only in the manifest
  (toggling cools neither cache nor manifest). No gain claimed: nothing
  has been measured driving yet, the A/B decides.
  - `CLANCY_DRAIN_DEADLINE=1`: deadline (EDF) upload queue — first copy
    (the placeholder on screen) before refills, which get 16 frames of
    slack; reading FIFO and the guaranteed head are kept, only under
    cap/budget. It replaces PRIO in the A/B.
  - `CLANCY_TEX_AGE=1`: placeholder age in release (first-copy/refill
    buckets and the oldest deferred), to measure the tail.
  - `CLANCY_DETILE_CACHE=1`: count-only gate for a detile cache
    (repetitions by source+geometry hash, small/tail CPU cost and hash
    cost); no disk cache yet — it only gets built if the gate proves it.
  - `CLANCY_BLOB_FSYNC=1`: `sync_data` before the pipeline blob rename
    (post-crash durability; cost on the writer thread already counted).
  - How to test, one factor at a time on the same route, second run of
    each side: baseline → TEX_AGE only → swap PRIO for DRAIN_DEADLINE;
    detile gate in a separate session. Rollback: remove the flag from the
    extra-variables field, no new build.
- Launcher: measurement pre-flight in SUPPORT (one click snapshots
  flags/config/hash/driver/pagefile/manifest, baseline and diff, changing
  no settings) and an optional Spotify card in GAME & MOD (detects the
  ViceHook/VISE loader, mod on/off, ini and desktop source; disabled with
  a reason when something is missing, no bundled installer, no dead
  button). Wording in all 11 languages.
- First-cargo fixes: pre-flight diff lifetime and texevents test imports.
- Tests: launcher 85 and clancy-gpu 780 green; both release builds checked.
- Not V3 yet: texture still has to prove itself in the driving test.

## V2.18 \u2014 batched GPU detile behind flags and an audited launcher
- Two new GPU detile flags, **off by default** and runtime-only in the
  manifest (toggling cools neither cache nor manifest). No gain claimed:
  nothing has been measured driving yet, the A/B decides.
  - `CLANCY_DETILE_BATCH_STATE=1`: a run of detile dispatches sets the root
    signature + PSO once per run instead of once per mip; each mip's
    constant/view binds are untouched.
  - `CLANCY_DETILE_SMALL=1` (only with `CLANCY_DETILE_WIDE=1`): the GPU
    detile small floor drops from 16 KiB to 4 KiB, so small mips detile on
    the GPU instead of a CPU worker; it may help or hurt (small dispatch),
    watch `small`/`no-scratch` in the detile statistics lines.
  - How to test, one factor at a time on the same route, second run of each
    side: baseline without the new flags \u2192 BATCH_STATE only \u2192 SMALL
    only. Check `on=true` on the flag's `perf:` log line. Rollback: remove
    the flag from the extra-variables field, no new build.
- Launcher audited code by code: the game-folder field no longer eats the
  backslash while typing; F10 density, 120/240 cap and XeSS changes come
  back to the launcher; a second open launcher no longer counts as the game
  running; saves in a neighbouring BIGBIG folder are detected; the updater
  pairs the BIGBIG zip with its own checksum and sorts a pre-release before
  its release; `launcher.ini` is written atomically; the logs zip and cache
  clearing run off the window thread; moving the cache merges into what is
  already there; focus ring on Updates, Home/End on sliders, an honest
  "installing" state, PLAY hover contrast fixed, `CLANCY_NAME=` placeholder
  in all 11 languages, public-fork wording, a release-notes button and
  `launcher-crash.log` beside the exe.
- Tests: launcher 79 and clancy-gpu 771 green; both release builds checked.
- Not V3 yet: texture still has to prove itself in the driving test.

## V2.17 \u2014 top 3 supporters, shader GUARDS and autosave instrumentation
- Top 3 supporters in the dock above \u201cSupport the project\u201d, with gold,
  silver and bronze trophies, name and amount; the SUPPORT list is now podium
  cards with trophy, medal border and message. Real list from the donors
  branch, no invented names; at minimum size the block is omitted without
  overlapping.
- New GUARDS pass (2048) in CLANCY_SHADER_OPT (ALL 255\u21922303): a guarded
  select read only on one side of the guard yields the right arm through
  shared ALU. A/B: CLANCY_SHADER_OPT=255 vs 2303, measured on the second run
  of each side.
- Autosave instrumentation: submit time (including lock wait) and one
  `game save: committed` line with container/blobs/written/ms per save, to
  cross-check against long frames. No behaviour change.
- Note: the first launch is a cold prewarm (the shader optimiser edit cools
  the cache/manifest once) \u2014 it is not a measurement run.
- Not V3 yet: texture still has to prove itself in the driving test.

## V2.16 — shader INT_RANGE and mips_send panic fixed
- New INT_RANGE pass (128) in CLANCY_SHADER_OPT (ALL 127→255): removes
  redundant unsigned address clamps/masks and collapses integer cast chains,
  exact integer arithmetic only, no memory/float changes. Trimmed port without
  the descriptor special cases. A/B: CLANCY_SHADER_OPT=127 vs 255, measured on
  the second run of each side.
- Fixed the V2.15 mips_send panic (black screen on the first GPU detile): a
  scheduled GpuUpload run fell into a standalone unreachable match; pure
  mip_steps/MipStep segmentation with no allocation, 3-barrier batching and
  queue order preserved.
- Tests: clancy-shader 181 and clancy-gpu 769 green.
- Note: the first launch is a cold prewarm (shader cache and manifest cool
  once due to the optimiser edit) — it is not a measurement run.
- Not V3 yet: texture still has to prove itself in the driving test.

## V2.15 ? detile tail, early textures and working switches
- GPU detile addresses 2D non-XOR tail mips (was 73% of refusals, 7.1 GiB on
  CPU) and wide scratch 4?8 arenas; mips_send barriers batched (3 calls per
  run instead of 3?4 per mip).
- Early textures: cap 512?2048 and 2 threads, against sending-textures hitch.
- Ultimate Edition / Vice City Pack switches + extra Store IDs working in
  GAME AND MODS, off by default; density and LivePix in SUPPORT with Top
  supporters via the donors branch (secrets only in the GitHub environment).
- Repo now at github.com/bignubinho/BigBig: update, donors and links updated.
  Updater with safe rollback and mandatory SHA-256; Enter no longer starts
  the game while a field is focused; 26 keys translated in 9 languages.
- Not V3 yet: texture still has to prove itself in the driving test.

## V2.14 — clean professional launcher
- Tabs INÍCIO, GRÁFICO, CONTROLES, JOGO E MOD, SUPORTE/APOIO
  (Home, Graphics, Controls, Game & Mods, Support).
- Neutral graphite, discreet pink/orange/blue neon, no glow, copied from no
  other launcher. LivePix above PLAY, Updates beside the language picker,
  "Projeto de BigNubinho" tagline.
- First public release in this repository, clean zip + `.sha256`.

## V2.13 — own update
- Launcher checks this repo's releases on open (silent); the Updates button
  beside the language picker checks and installs in one go.
- SHA-256 verified before swapping, `.old` backup, rollback, config, saves
  and cache preserved. Never installs official Clancy over itself.

## V2.12 — LivePix + selective 1.8.4 package
- Prominent LivePix button above PLAY ("Ajude o projeto" / Support the project).
- Selective backports from Clancy 1.8.4, one commit per item: streamed-range
  lookup, full-heap allocator without scanning free blocks, kept views and
  host copy freed immediately, Ctrl tap, mouse recapture, headlight, warm
  list preserved.

## V2.11 — population density + budgeted drain + zlib store
- Pedestrians and traffic at 25/50/75/100%, default 100%, launcher and live
  in F10.
- Streaming loads (not-yet-uploaded mip read from upload memory).
- Drain time budget: 2 ms on top of the 4 MB cap, against stutter.
- Zlib store against repeated inflate of zlib-only requests.
- Session log: 32.7 native fps median in-world, frame P95 38.7 ms
  (caveats in docs/BIGBIG-LOGS.en.md).

## V2.10 — original launcher, no deformation
- Fixed layout that squeezed text and overlapped the command dock.

## V2.9 — 100% original launcher
- New layout (rail + dock), own reorganization, pink/orange/blue neon,
  PLAY always visible. Without copying Clancy's new launcher.

## V2.8 — wide detile, stage A
- 4×16 MiB scratch, 2D arrays accepted, small threshold 64→16 KiB, byte stats.
- Instrumentation on: preparing timings, hitch, joinwake in report mode.

## V2.7 — capped, prioritized drain
- 4 MB drain cap + priority (reading first, anti-starvation FIFO head,
  rest smallest-first). Textures ~80% in the driving test.

## V2.6 — 16x anisotropy + neon launcher
- Opt-in 16x anisotropy floor, detile refusal counter by reason.
- Textures ~70% in the driving test.

## V2.5 — code audit applied
- Filled levels actually enabled in release for the first time (was a no-op).
- Upstream update truly disabled (no network, no installing Clancy over
  itself), upstream donation removed, single flag parser, manifest fixed,
  fast-FP with strict cone, preparing/drain instrumentation.
- Clean launcher (later replaced by the original V2.9/V2.14).

## V2.4 — mips read pool + workers (reverted)
- Recording workers 6, thin translators 4 and mips read pool made fps and
  textures worse in testing; reverted the same day. Kept on record so it is
  not repeated.

## V2.3 — pool native + admission counters
- Opt-in native pool and counters proved the pool was not the ceiling
  (2.6 GB used, zero refusals). Hypothesis killed with evidence.

## V2.2 — streaming package enabled
- Upscaler secondary bias fixed, GPU detile, upload arenas, heap retention,
  geometry whole, thin lists, filled levels, early textures — at Series X
  parity with upstream.

## V2.1 — pipeline residency fix
- `pipelines_all` compiles and stores blobs on disk without keeping
  everything resident (heavy residency tanked fps and VRAM). `extra` parser
  fixed.
- Thin lists measured: **+4–5 fps** while driving. It stays.

## V2.0 — parity
- Fork on tag v1.8.3, visible-only rename (BIGBIG), own cache and data,
  pink/orange/black identity, reduced central F9, cullfirst, warm manifest
  fixed, 3 in-world worker cap on the Ryzen 5600.

## Before V2.0 (foundation)
- Full audit of the base and lineages (vodka, vodka-rdna, LarpCity
  1.3.1-amd, larp 4.7): thin lists, async compute behind a flag, joinwake,
  opt-in submit ahead, arenas, GPU detile, filled levels, early textures —
  each piece behind a flag, with A/B and a hard ms-gain criterion.
