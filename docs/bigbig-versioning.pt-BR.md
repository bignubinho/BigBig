# BIGBIG — versionamento

**Português (Brasil)** · [English](bigbig-versioning.md)

Versão visível (subtítulo do launcher, painéis F9, título da janela,
`--version`): `V<major>.<minor>`, ex. `V2.1`. O arquivo `VERSION` do deploy
pode acrescentar o describe do git depois dela (`V2.1 (v1.8.3-29-gee09c07)`)
só para rastreabilidade até o commit exato; o describe e a versão upstream do
workspace (`1.8.3`) não são o nome visível principal.

Regra (Diego, 13/12/2026): o deploy de paridade começa em **V2.0**; cada
deploy seguinte sobe o minor (V2.1, V2.2, ...); mudança grande e
significativa sobe o major (V3.0). Redeploy de correção da mesma release
mantém a versão.

`BIGBIG_VERSION` na raiz do repo guarda a versão do *próximo* deploy (ou de
um redeploy de correção pendente). O script de deploy lê esse arquivo, carimba
no build (`BIGBIG_DISPLAY_VERSION` e `CLANCY_RELEASE_VERSION`) e no arquivo
`VERSION` da pasta de deploy, depois sobe o minor no arquivo e commita o bump.
