# BIGBIG

**Projeto de BigNubinho.** A personal fork of
[Clancy](https://github.com/ka1qux/clancy-larp) (base v1.8.3), built and
measured on one PC: **AMD Radeon RX 9070 16 GB + Ryzen 5 5600 + 32 GB
DDR4-3200**, Windows 11, 2560×1440.

Goal: **everything on full, 35 native fps, without making the picture ugly.**
Frame generation helps smoothness but does not count as native fps. Lowering
quality is a temporary palliative, never the solution.

![BIGBIG launcher](docs/images/bigbig-launcher.png)

> **This repository contains no game files, code or assets.** You need your
> own copy of the game. Not affiliated with or endorsed by the game's
> developer or publisher.

**Support:** [LivePix](https://livepix.gg/bignubinho) — the launcher also has
an "Ajude o projeto" button above PLAY. **Updates:** the launcher checks this
repository's releases on open; the header button verifies and installs with
SHA-256 checked, backup and rollback, preserving config, saves and cache. It
never installs upstream Clancy over your install.

## What BIGBIG changes

Measured on the PC above, with logs and same-route A/B. Details (pt-BR):
[docs/BIGBIG-NOTAS.md](docs/BIGBIG-NOTAS.md),
[CHANGELOG.md](CHANGELOG.md), [docs/BIGBIG-LOGS.md](docs/BIGBIG-LOGS.md).

- **Original launcher**, clean and professional: INÍCIO, GRÁFICO, CONTROLES,
  JOGO E MOD, SUPORTE/APOIO. PLAY always visible, LivePix above it, Updates
  beside the language picker, own sliders, advanced options behind an
  explicit open. Discreet pink/orange/blue neon, copied from nobody.
- **Driving textures** (the central problem): wide GPU detile (4×16 MiB
  scratch), drain capped at 4 MB with priority and a 2 ms time budget,
  early textures (make-ahead), filled levels working in release, 16x
  anisotropy, fixed upscaler secondary bias, streaming loads, zlib store
  against repeated inflate.
- **Fps**: thin/deferred lists (+4–5 fps measured), cullfirst, upload
  arenas, heap retention, in-world worker cap for the Ryzen 5600, selective
  backports from newer Clancy releases, one item per commit.
- **Working population density**: pedestrians and traffic at
  25/50/75/100%, default 100%, in the launcher and live in F10.
- **Honest diagnostics**: admission and detile-refusal counters, preparing/
  drain timings, long-frame hitch reporting, reduced central F9 panel.

## Current state (V2.14)

Textures about **80%** by driving tests; placeholder and blur much improved,
not finished. **It only becomes V3 when car, terrain and pedestrian textures
are fixed while driving**, without losing fps. Reference session (V2.11):
32.7 native fps median in-world, frame P95 38.7 ms; GPU detile prepared rose
from 3.5% to **11.3%** of mips. Full numbers and caveats in
[docs/BIGBIG-LOGS.md](docs/BIGBIG-LOGS.md).

## Test it

Download the latest [release](https://github.com/tomazdih-svg/BigBig/releases)
zip, check the `.sha256`, extract to its own folder, open `BIGBIG.exe`, point
it at your own copy of the game. Third-party DLLs are fetched by the launcher
on first open. Measure on the same fast driving route, ~3 minutes, frame
generation off for native numbers, nothing compiling alongside.

## Credits

All credit for the compatibility layer goes to **Clancy** and the chain of
projects behind it — VIctory, larp, larp-amd and contributors. Full origin
in [NOTICE](NOTICE), kept intact. License: [GPL-3.0-or-later](LICENSE).
