# BIGBIG

**Português (Brasil)** · [English](README.en.md)

**Projeto de BigNubinho.** Fork pessoal do [Clancy](https://github.com/ka1qux/clancy-larp)
(base v1.8.3), feito e medido em um PC só: **AMD Radeon RX 9070 16 GB +
Ryzen 5 5600 + 32 GB DDR4-3200**, Windows 11, 2560×1440.

A meta é simples e teimosa: **tudo no full, 35 fps nativos, sem deixar o
gráfico feio**. Frame Generation ajuda na fluidez, mas não conta como fps
nativo. Baixar qualidade é paliativo temporário, nunca a solução.

![Launcher BIGBIG](docs/images/bigbig-launcher.png)

*Preview histórico do launcher BIGBIG V2.14. O launcher atual é o da
**V4.05**, aprovado e congelado e mantido na **V4.06** (hero grande,
cards Quality em uma linha, INÍCIO · GRÁFICO · CONTROLES · JOGO E MOD ·
SUPORTE/APOIO); captura nova pendente.*

> **Este repositório não contém arquivos, código nem assets do jogo.**
> Você precisa da sua própria cópia. O projeto não é afiliado nem endossado
> pela desenvolvedora ou editora do jogo.

**Apoie o projeto:** [LivePix — livepix.gg/bignubinho](https://livepix.gg/bignubinho)
(também há o botão **Ajude o projeto** acima do JOGAR no launcher).

**Atualização:** o launcher verifica as releases deste repositório ao abrir.
O botão **Atualizações**, ao lado do idioma, verifica e instala tudo junto,
com SHA-256 conferido, backup e rollback — preservando sua configuração,
saves e cache. Ele nunca instala o Clancy oficial por cima.

English: [README.en.md](README.en.md)

## O que o BIGBIG muda

Tudo medido no PC acima, com log e A/B na mesma rota. Detalhes em
[docs/BIGBIG-NOTAS.md](docs/BIGBIG-NOTAS.md), histórico em
[CHANGELOG.md](CHANGELOG.md) e números em [docs/BIGBIG-LOGS.md](docs/BIGBIG-LOGS.md).

- **Launcher 100% próprio** (V4.05, aprovado, congelado e mantido na
  V4.06): hero grande com arte procedural nossa, cards Quality comparáveis em uma linha (Fim de semana jogável, Equilibrado,
  Detalhe, PS5 Pro (AMD) diagnóstico, Máximo), prontidão real, INÍCIO,
  GRÁFICO, CONTROLES, JOGO E MOD, SUPORTE/APOIO, JOGAR único no hero,
  LivePix, Atualizações ao lado do idioma e persistência corrigida
  (configuração salva não é sobrescrita na abertura).
- **Textura dirigindo** (o problema central): detile GPU largo (scratch
  4×16 MiB), drain com teto de 4 MB + prioridade + orçamento de 2 ms,
  early textures (make-ahead), filled levels funcionando em release,
  anisotropia 16x, secondary bias do upscaler corrigido, streaming loads,
  store zlib contra inflate repetido.
- **Fps**: thin/deferred lists (+4–5 fps medidos), cullfirst, arenas de
  upload, retenção de heaps, cap de workers in-world para o Ryzen 5600,
  pacote seletivo de correções das versões novas do Clancy (alocador,
  views, lookup streamed, Ctrl, mouse, farol, warm list) — um item por
  commit, sem sobrescrever o BIGBIG.
- **Densidade populacional funcional**: pedestres e tráfego em
  25/50/75/100%, padrão 100%, no launcher e ao vivo no F10. Mundo mais
  vazio é escolha sua, declarada — não é correção de textura.
- **Diagnóstico honesto**: contadores de admissão e de recusa do detile,
  tempos de preparing/drain, hitch de frame longo, F9 reduzido central.
  Peça que não ganha em ms ou deixa o jogo feio sai ou fica desligada.
- **Células A/B da V4.06** (opt-in, **OFF por padrão** no launcher):
  drain visível +12 MiB, contadores de diagnóstico
  mip-gap/census/drain-stats, detile job-list+grupo e kernel heap C++
  sombra (K0), além do contador DirectSlab honesto. São instrumentos de
  medição, não ganho declarado.

## Estado atual (V4.06 publicada)

- **Versão publicada mais recente: V4.06**, com o launcher da V4.05
  mantido congelado (aprovado). A V4.06 traz as células A/B opt-in OFF
  listadas acima; nada novo ligado por padrão. Histórico completo em
  [CHANGELOG.md](CHANGELOG.md).
- **Massinha/delay de textura ainda não resolvidos.** No log da sessão
  V4.03, a fila pré-cópia adiou 13.358 grupos, 1.097 visíveis na tela,
  e o kept saturou em ~2.048 MiB — a espera é na fila antes da cópia.
  Nenhum ganho é declarado sem A/B na mesma rota, sem Frame Generation,
  com o Diego dirigindo e avisando o fim do teste para leitura do log.
- Opções de imagem novas (V4.02) são opt-in desligadas por padrão, com
  custo visível no launcher: AF 16x e texturas distantes AMD.
- **Benchmarks são datados por versão.** A sessão de referência V2.11
  (32,7 fps nativos de mediana; 29,3 fps e P95 42,3 ms no trecho pesado
  comparável) é histórica e não descreve a V4.06. Números e ressalvas
  em [docs/BIGBIG-LOGS.md](docs/BIGBIG-LOGS.md); não compare versões
  diferentes como se fossem a mesma build.

## Hardware alvo

| Peça | Alvo do BIGBIG |
|---|---|
| GPU | AMD Radeon RX 9070 16 GB (RDNA4) |
| CPU | Ryzen 5 5600 (6 núcleos / 12 threads) |
| RAM | 32 GB DDR4-3200 (2×16 GB, dual channel) |
| Tela | 2560×1440 |
| Sistema | Windows 11 x64 |

Outro hardware pode se comportar diferente; nada aqui foi ajustado para ele.
O BIGBIG é sob medida para este PC — otimização genérica para todo mundo
não é o objetivo.

## Como testar

1. Baixe o zip da [release mais recente](https://github.com/bignubinho/BigBig/releases)
   e confira o `.sha256`.
2. Extraia numa pasta própria (não por cima de outra instalação).
3. Abra o `BIGBIG.exe`, aponte para a pasta da **sua** cópia do jogo e jogue.
   DLLs de terceiros não vão no zip: o launcher busca na primeira abertura.
4. Para medir de verdade: mesma rota rápida de carro, uns 3 minutos,
   Frame Generation desligado só na medição nativa, sem compilar nada junto.
   Compare mediana/P95/P99, placeholder, borrão e travadinha.
5. Densidade populacional: teste 100% contra 75% na mesma rota antes de
   decidir. Padrão é 100%.

## Créditos

Todo o mérito da camada de compatibilidade é do **Clancy** e da cadeia de
projetos atrás dele — VIctory, larp, larp-amd e contribuidores. A origem
completa está em [NOTICE](NOTICE), preservado intacto. O BIGBIG é um fork
pessoal com launcher próprio, trabalho de textura/streaming e pacing, e
backports seletivos medidos no hardware acima.

Licença: [GPL-3.0-or-later](LICENSE), a mesma da base.

## Documentação nossa

- [CHANGELOG.md](CHANGELOG.md) — histórico de versões do BIGBIG (V2.0 → V4.06)
- [docs/BIGBIG-NOTAS.md](docs/BIGBIG-NOTAS.md) — notas de melhoria e decisões
- [docs/BIGBIG-LOGS.md](docs/BIGBIG-LOGS.md) — logs resumidos e medições
- [docs/bigbig-update.md](docs/bigbig-update.md) — como o update próprio funciona
- [docs/bigbig-versioning.pt-BR.md](docs/bigbig-versioning.pt-BR.md) — regra de versionamento
- [docs/DOCS.pt-BR.md](docs/DOCS.pt-BR.md) - índice da documentação (pt-BR e inglês)

A documentação técnica herdada da base (controles, variáveis de ambiente,
cache de shaders etc.) continua em `docs/`, com os créditos de origem.
