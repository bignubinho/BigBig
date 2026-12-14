# BIGBIG versioning

[Português (Brasil)](bigbig-versioning.pt-BR.md) · **English**

Visible version (launcher subtitle, F9 panels, window caption, `--version`):
`V<major>.<minor>`, e.g. `V2.1`. The deployed `VERSION` file may append the
git describe after it (`V2.1 (v1.8.3-29-gee09c07)`) only for traceability to
the exact commit; the describe and the upstream workspace version (`1.8.3`)
are not the main visible name.

Rule (Diego, 13/12/2026): the parity deploy starts at **V2.0**; every
following deploy increments the minor (V2.1, V2.2, ...); a large,
significant change increments the major (V3.0). A correction redeploy of the
same release keeps its version.

`BIGBIG_VERSION` at the repo root holds the version of the *next* deploy
(or of a pending correction redeploy). The deploy script reads it, stamps it
into the build (`BIGBIG_DISPLAY_VERSION` and `CLANCY_RELEASE_VERSION`) and
the deploy folder's `VERSION` file, then bumps the minor in the file and commits the
bump.
