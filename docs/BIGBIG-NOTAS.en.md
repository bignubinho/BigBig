# BIGBIG — improvement notes

[Português (Brasil)](BIGBIG-NOTAS.md) · **English**

Decisions, findings and why each piece exists. Measurement always on the same
PC (RX 9070 16 GB + Ryzen 5 5600 + 32 GB DDR4-3200, 2560×1440) and, when
possible, on the same driving route. Acceptance criterion: a piece gaining
less than 0.5 ms on the median and less than 2 ms on P95 is removed or stays
off; a piece gaining fps by making the game ugly is also removed.

## The central problem: textures while driving

White placeholder cars, blurry signs and billboards, ground without sharpness
at speed. Not a missing asset and not motion blur (already off in the data,
with proof). It is admission and throughput: streaming demand above what the
layer delivers per frame, with serial preparing and an uncapped drain fighting
the title for CPU on 6 cores.

What actually attacked it, in evidence order:

1. **Thin/deferred lists** — +4–5 fps measured. Stays on.
2. **Upscaler secondary bias** — the bias the title writes was being dropped;
   fixed with a clamp. Do not stack automatic mip bias on top: it would double
   the bias, with shimmer and more demand.
3. **16x anisotropy** — opt-in floor; ground and signs gained sharpness.
4. **Filled levels in release** — was a no-op in release due to a bug; fixed
   in V2.5. Before that, it had never helped.
5. **Capped, prioritized, time-budgeted drain** — 4 MB + priority + 2 ms.
   The stutter was a repeated wide tail, not an isolated hitch.
6. **Wide GPU detile** — accepted only 3.5% of mips; with 4×16 MiB scratch,
   2D arrays and a lower small threshold, it rose to 11.3% and no-scratch
   refusals collapsed. Tail and small still dominate refusals (next stage).
7. **Early textures (make-ahead)** — a dedicated thread builds textures ahead
   of the drain; in the log it built almost twice as many as the drain.
8. **Streaming loads + zlib store** — not-yet-uploaded mip read from upload
   memory; repeated zlib-only requests enter the decoded store instead of
   inflating again on every read.

## Hypotheses killed with evidence

- **Streaming pool as ceiling**: counters showed 2.6 GB used of 6.2 GB and
  zero refusals. It was not the ceiling.
- **Fewer workers**: recording 8→6, translators 6→4 and mips read pool
  together made fps and textures worse (V2.4). Reverted; do not repeat
  without new evidence.
- **High sharpening**: 0.6 hurt fps without fixing blur; max sharpening is an
  A/B confounder, test ceiling 0.2.
- **All pipelines resident**: 17.4 GB private commit and high GPU wait
  tanked fps (V2.0). Compile and store on disk, without residency.
- **Re-downloading shaders**: warm cache and manifest reusing blobs without
  compiling from scratch. Placeholder is admission/throughput, not a missing
  shader.
- **RAM**: mixed kits at 2400 MT/s held the ceiling down; 2×16 GB dual
  channel at 3200 MT/s helped, but did not fix admission or the upscaler.

## Launcher

Three generations to get it right: 16-bit retro (rejected), generic clean
(rejected for looking like the original frontend), original neon (deformed,
fixed) and the current clean professional one — INÍCIO, GRÁFICO, CONTROLES,
JOGO E MOD, SUPORTE/APOIO, neutral graphite, discreet neon, dominant PLAY,
LivePix above it, Updates beside the language picker. UX reference
(Steam/Xbox/Riot: simple navigation, clear zones), copying nobody.
Everything ported must work: no dead buttons.

## Population density

Selective port of the Clancy 1.8.5 mechanism: pedestrians and traffic at
25/50/75/100%, default 100%, launcher and live in F10. Upstream measured ~12%
more frames at 25% isolating CPU at 720p. Here it is a declared user A/B:
emptier world in exchange for fps, never a hidden default nor a "fix".

## Update and publishing

Own update pointing only at this repository: checks on open, button beside
the language picker, installs the release zip with SHA-256 verified, backup
and rollback, preserving config, saves and cache. Never installs official
Clancy over itself. LivePix is only the public page URL in code; no API key
in the repository — top supporters, when it lands, reads a list published by
a CI job with the secret outside the code.

## Known queue

- Detile stage B (tail): isolated probe before porting anything.
- Selective package from newer Clancy versions, one item per commit.
- Async compute and visual fast-FP A/B, one factor at a time, FG off for
  native measurement.
- Async residency in slices, behind an off-by-default flag.
- Working Ultimate Edition / Vice City Pack / Store IDs switches.
- V3 only with textures fixed while driving.
