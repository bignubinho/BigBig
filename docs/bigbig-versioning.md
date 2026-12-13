# BIGBIG versioning

Visible version (launcher subtitle, window, `VERSION`, `--version`):
`V<major>.<minor> (<git describe>)`, e.g. `V2.0 (v1.8.3-25-g501c198)`.
The describe stays for traceability to the exact commit.

Rule (Diego, 13/12/2026): the parity deploy starts at **V2.0**; every
following deploy increments the minor (V2.1, V2.2, ...); a large,
significant change increments the major (V3.0).

`BIGBIG_VERSION` at the repo root holds the version of the *next*
deploy. The deploy script reads it, stamps it into the build
(`CLANCY_RELEASE_VERSION`) and `D:\canct\BigBig\VERSION`, then bumps
the minor in the file and commits the bump.
