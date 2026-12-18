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

*Historical preview of the BIGBIG V2.14 launcher. The current launcher is
the **V4.05** one, approved and frozen and kept in **V4.06** (large hero,
Quality cards in one row, INÍCIO · GRÁFICO · CONTROLES · JOGO E MOD ·
SUPORTE/APOIO — Home, Graphics, Controls, Game & Mods, Support); a new
capture is pending.*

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

- **100% original launcher** (V4.05, approved, frozen and kept in
  V4.06): large hero with our own procedural
  art, comparable Quality cards in one row (Playable weekend, Balanced, Detail,
  PS5 Pro (AMD) diagnostic, Max), real readiness, INÍCIO, GRÁFICO,
  CONTROLES, JOGO E MOD, SUPORTE/APOIO, a single PLAY in the hero, LivePix,
  Updates beside the language picker, and fixed persistence (saved settings
  are not overwritten on open).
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
- **V4.06 A/B cells** (opt-in, **OFF by default** in the launcher):
  visible drain +12 MiB, mip-gap/census/drain-stats diagnostic counters,
  detile job-list+group and a shadow C++ heap kernel (K0), plus the honest
  DirectSlab counter. These are measurement instruments, not a claimed gain.

## Current state (V4.06 published)

- **Latest published release: V4.06**, keeping the approved, frozen V4.05
  launcher. V4.06 adds the opt-in OFF A/B cells listed above; nothing new
  is on by default. Full history in [CHANGELOG.en.md](CHANGELOG.en.md).
- **Clay-like textures / texture delay are not fixed yet.** In the V4.03
  session log, the pre-copy queue deferred 13,358 groups, 1,097 of them
  visible on screen, and kept saturated at ~2,048 MiB — the wait is in the
  queue before the copy. No gain is claimed without same-route A/B, frame
  generation off, with Diego driving and reporting the end of the run for
  log reading.
- New image options (V4.02) are opt-in and off by default, with visible
  cost in the launcher: AF 16x and AMD distant textures.
- **Benchmarks are dated by version.** The V2.11 reference session
  (32.7 native fps median; 29.3 fps and P95 42.3 ms in the comparable heavy
  stretch) is historical and does not describe V4.06. Numbers and caveats
  in [docs/BIGBIG-LOGS.en.md](docs/BIGBIG-LOGS.en.md); do not compare
  different versions as if they were the same build.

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

1. Download the zip from the [latest release](https://github.com/bignubinho/BigBig/releases)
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

- [CHANGELOG.en.md](CHANGELOG.en.md) — BIGBIG version history (V2.0 → V4.06)
- [docs/BIGBIG-NOTAS.en.md](docs/BIGBIG-NOTAS.en.md) — improvement notes and decisions
- [docs/BIGBIG-LOGS.en.md](docs/BIGBIG-LOGS.en.md) — summarized logs and measurements
- [docs/bigbig-update.md](docs/bigbig-update.md) — how the own update works
- [docs/bigbig-versioning.md](docs/bigbig-versioning.md) — versioning rule
- [docs/DOCS.en.md](docs/DOCS.en.md) — documentation index

Technical documentation inherited from the base (controls, environment
variables, shader cache, etc.) remains in `docs/`, with origin credits.
