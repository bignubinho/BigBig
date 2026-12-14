# BIGBIG

[Português (Brasil)](README.md) · **English**

**Projeto de BigNubinho.** A personal fork of
[Clancy](https://github.com/ka1qux/clancy-larp) (base v1.8.3), built and
measured on one PC: **AMD Radeon RX 9070 16 GB + Ryzen 5 5600 + 32 GB
DDR4-3200**, Windows 11, 2560×1440.

The goal is simple and stubborn: **everything on full, 35 native fps, without
making the picture ugly.** Frame generation helps smoothness but does not
count as native fps. Lowering quality is a temporary palliative, never the
solution.

![BIGBIG launcher](docs/images/bigbig-launcher.png)

*Faithful preview of the BIGBIG V2.14 launcher (INÍCIO · GRÁFICO · CONTROLES ·
JOGO E MOD · SUPORTE/APOIO — Home, Graphics, Controls, Game & Mods, Support).*

> **This repository contains no game files, code or assets.** You need your
> own copy of the game. The project is not affiliated with or endorsed by the
> game's developer or publisher.

**Support the project:** [LivePix — livepix.gg/bignubinho](https://livepix.gg/bignubinho)
(the launcher also has an **Ajude o projeto** / Support the project button
above PLAY).

**Updates:** the launcher checks this repository's releases on open. The
**Atualizações** (Updates) button, beside the language picker, checks and
installs in one go, with SHA-256 verified, backup and rollback — preserving
your config, saves and cache. It never installs official Clancy over itself.

## What BIGBIG changes

Everything measured on the PC above, with logs and same-route A/B. Details in
[docs/BIGBIG-NOTAS.en.md](docs/BIGBIG-NOTAS.en.md), history in
[CHANGELOG.en.md](CHANGELOG.en.md), numbers in
[docs/BIGBIG-LOGS.en.md](docs/BIGBIG-LOGS.en.md).

- **100% original launcher**, clean and professional: INÍCIO, GRÁFICO,
  CONTROLES, JOGO E MOD, SUPORTE/APOIO. PLAY always visible, LivePix above
  it, Updates beside the language picker, own sliders, advanced options
  behind an explicit open. Discreet pink/orange/blue neon, copied from no
  other launcher.
- **Driving textures** (the central problem): wide GPU detile (4×16 MiB
  scratch), drain capped at 4 MB with priority and a 2 ms time budget, early
  textures (make-ahead), filled levels working in release, 16x anisotropy,
  fixed upscaler secondary bias, streaming loads, zlib store against repeated
  inflate.
- **Fps**: thin/deferred lists (+4–5 fps measured), cullfirst, upload arenas,
  heap retention, in-world worker cap for the Ryzen 5600, selective backports
  from newer Clancy releases (allocator, views, streamed lookup, Ctrl, mouse,
  headlight, warm list) — one item per commit, without overwriting BIGBIG.
- **Working population density**: pedestrians and traffic at 25/50/75/100%,
  default 100%, in the launcher and live in F10. An emptier world is your
  declared choice — not a texture fix.
- **Honest diagnostics**: admission and detile-refusal counters,
  preparing/drain timings, long-frame hitch reporting, reduced central F9
  panel. A piece that gains nothing in ms or makes the game ugly is removed
  or stays off.

## Current state (V2.14)

- Textures about **80%** by driving tests; placeholder and blur much improved,
  not finished. **It only becomes V3 when car, terrain and pedestrian
  textures are fixed while driving**, without losing fps.
- Reference session V2.11: in-world **32.7 native fps** (median of windows),
  frame P95 38.7 ms; in the comparable heavy stretch, 29.3 fps and P95
  42.3 ms. GPU detile prepared rose from 3.5% to **11.3%** of mips. Full
  numbers and caveats in [docs/BIGBIG-LOGS.en.md](docs/BIGBIG-LOGS.en.md).
- Known remaining bottlenecks: detile tail, preparing tail in the heavy
  stretch, and texture hitch.

## Target hardware

| Part | BIGBIG target |
|---|---|
| GPU | AMD Radeon RX 9070 16 GB (RDNA4) |
| CPU | Ryzen 5 5600 (6 cores / 12 threads) |
| RAM | 32 GB DDR4-3200 (2×16 GB, dual channel) |
| Display | 2560×1440 |
| System | Windows 11 x64 |

Other hardware may behave differently; nothing here was tuned for it. BIGBIG
is tailor-made for this PC — generic optimization for everyone is not the goal.

## Test it

1. Download the zip from the [latest release](https://github.com/tomazdih-svg/BigBig/releases)
   and check the `.sha256`.
2. Extract to its own folder (not over another install).
3. Open `BIGBIG.exe`, point it at **your own** copy of the game and play.
   Third-party DLLs are not in the zip: the launcher fetches them on first open.
4. To measure properly: same fast driving route, ~3 minutes, frame generation
   off only for the native measurement, nothing compiling alongside. Compare
   median/P95/P99, placeholder, blur and stutter.
5. Population density: test 100% against 75% on the same route before
   deciding. Default is 100%.

## Credits

All credit for the compatibility layer goes to **Clancy** and the chain of
projects behind it — VIctory, larp, larp-amd and contributors. Full origin in
[NOTICE](NOTICE), kept intact. BIGBIG is a personal fork with its own
launcher, texture/streaming and pacing work, and selective backports measured
on the hardware above.

License: [GPL-3.0-or-later](LICENSE), the same as the base.

## Our documentation

- [CHANGELOG.en.md](CHANGELOG.en.md) — BIGBIG version history (V2.0 → V2.14)
- [docs/BIGBIG-NOTAS.en.md](docs/BIGBIG-NOTAS.en.md) — improvement notes and decisions
- [docs/BIGBIG-LOGS.en.md](docs/BIGBIG-LOGS.en.md) — summarized logs and measurements
- [docs/bigbig-update.md](docs/bigbig-update.md) — how the own update works
- [docs/bigbig-versioning.md](docs/bigbig-versioning.md) — versioning rule
- [docs/DOCS.en.md](docs/DOCS.en.md) — documentation index

Technical documentation inherited from the base (controls, environment
variables, shader cache, etc.) remains in `docs/`, with origin credits.
