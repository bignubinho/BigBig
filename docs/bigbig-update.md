# BIGBIG automatic update

[Português (Brasil)](bigbig-update.pt-BR.md) · **English**

Status: **implemented** (`apps/clancy-launcher/src/update.rs`). The upstream
Clancy update check stays disabled on purpose: BIGBIG never downloads or
installs Clancy over itself. Credit to upstream is a read-only link.

How it works:

1. On open, and from the header button beside the language (verificar e
   atualizar, tudo junto), the launcher queries the public Releases API of
   the BIGBIG repository only
   (`api.github.com/repos/tomazdih-svg/BigBig/releases/latest`) and compares
   the tag with the display version. No account, no token in the client.
   The check on open is silent; a newer release turns the button neon pink
   with the version.
2. Installing downloads the release zip plus its `.sha256` and **verifies
   the hash before changing anything**.
3. It extracts to `.bigbig-update\` inside the folder, backs the current
   executables up as `.old`, swaps `BIGBIG.exe` and `bin\BigBig.exe` (plus
   `VERSION`/`BIGBIG_VERSION`/`LICENSE`/`NOTICE` when the zip carries
   them), and rolls back from the backup on any failure. The game must be
   closed; `launcher.ini`, `data\` and `cache\` are never touched.
4. `--update` on the command line only checks and prints the result.

Releases are published from the BIGBIG repository as a clean zip
(`BIGBIG.exe`, `bin\BigBig.exe`, `VERSION`, `BIGBIG_VERSION`, `LICENSE`,
`NOTICE`, README) plus its `.sha256`: no cache, no personal data, no
`launcher.ini`.
