# BIGBIG — atualização automática

**Português (Brasil)** · [English](bigbig-update.md)

Status: **implementado** (`apps/clancy-launcher/src/update.rs`). A verificação
de update do Clancy upstream fica desligada de propósito: o BIGBIG nunca baixa
nem instala o Clancy por cima de si mesmo. O crédito ao upstream é um link
somente leitura.

Como funciona:

1. Ao abrir, e pelo botão no cabeçalho ao lado do idioma (verificar e
   atualizar, tudo junto), o launcher consulta a API pública de Releases
   somente do repositório BIGBIG
   (`api.github.com/repos/tomazdih-svg/BigBig/releases/latest`) e compara a
   tag com a versão visível. Sem conta, sem token no cliente. A verificação
   ao abrir é silenciosa; release mais nova deixa o botão rosa neon com a
   versão.
2. Instalar baixa o zip da release mais o `.sha256` e **confere o hash antes
   de mudar qualquer coisa**.
3. Extrai para `.bigbig-update\` dentro da pasta, guarda os executáveis
   atuais como `.old`, troca `BIGBIG.exe` e `bin\BigBig.exe` (mais
   `VERSION`/`BIGBIG_VERSION`/`LICENSE`/`NOTICE` quando o zip os traz) e faz
   rollback do backup em qualquer falha. O jogo precisa estar fechado;
   `launcher.ini`, `data\` e `cache\` nunca são tocados.
4. `--update` na linha de comando só verifica e imprime o resultado.

As releases são publicadas a partir do repositório BIGBIG como zip limpo
(`BIGBIG.exe`, `bin\BigBig.exe`, `VERSION`, `BIGBIG_VERSION`, `LICENSE`,
`NOTICE`, README) mais o `.sha256`: sem cache, sem dado pessoal, sem
`launcher.ini`.
