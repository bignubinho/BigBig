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
