# BIGBIG automatic update (plan)

Status: **planned, not implemented.** The upstream Clancy update check stays
disabled on purpose: BIGBIG must never download or install Clancy over
itself. Credit to upstream is a read-only link, nothing more.

When the public BIGBIG repository exists, the launcher gets its own update
button:

1. "Check for updates" in the launcher (optional check on open, can be
   turned off).
2. Query the public Releases API of the BIGBIG repository only
   (`api.github.com/repos/<owner>/BIGBIG/releases/latest`) and compare the
   tag with `BIGBIG_VERSION`. No account and no token in the client.
3. If a newer version exists, show the changelog, download the release zip
   plus its `.sha256` file, and **verify the hash before changing
   anything**.
4. Apply only with game and launcher closed: extract to a temporary folder,
   back up the current executables, swap `BIGBIG.exe` and `bin\BigBig.exe`,
   and preserve `launcher.ini`, `data\` and `cache\` untouched. Any failure
   rolls back from the backup automatically.
5. Never point at the Clancy repository for updates.

Prerequisites: public repository plus a first clean release (zip + sha256,
with `LICENSE` and `NOTICE` inside, no cache, no personal data, no
`launcher.ini`). Implementation is its own front, after the first release.
