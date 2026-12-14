# Retired. This was the phase-0 build: it pinned
# CLANCY_RELEASE_VERSION=v1.8.3+bigbig.1, a version no current release
# carries, so running it today would stamp a wrong version into the
# binary and the pipeline cache fingerprint. It refuses instead of
# building the wrong thing.
#
# Current flow: build the two executables the usual way (see the deploy
# notes / CHANGELOG), stage them as BIGBIG.exe + bin\BigBig.exe, then
# package with the whitelist:
#
#   powershell -File tools\bigbig-package.ps1 -ExeDir <staging>
#   powershell -File tools\bigbig-package.ps1 -VerifyOnly <zip>
$ErrorActionPreference = 'Stop'
throw 'tools\bigbig-build.ps1 is retired (phase-0 version pin); use tools\bigbig-package.ps1 -ExeDir <staging> to package a build'
