# BigBig fase 0: build release reproduzivel sobre a tag oficial v1.8.3.
# Versao exibida pelo clancy.exe via CLANCY_RELEASE_VERSION; Cargo/VERSION
# ficam 1.8.3 (order_of do update nao parseia sufixo +bigbig e a versao do
# Cargo entra no fingerprint do cache de pipelines).
$env:CLANCY_RELEASE_VERSION = 'v1.8.3+bigbig.1'
cargo build --locked --release -p clancy -p clancy-launcher
exit $LASTEXITCODE
