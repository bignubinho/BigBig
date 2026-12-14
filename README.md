# BIGBIG

**Português (Brasil)** · [English](README.en.md)

**Projeto de BigNubinho.** Fork pessoal do [Clancy](https://github.com/ka1qux/clancy-larp)
(base v1.8.3), feito e medido em um PC só: **AMD Radeon RX 9070 16 GB +
Ryzen 5 5600 + 32 GB DDR4-3200**, Windows 11, 2560×1440.

A meta é simples e teimosa: **tudo no full, 35 fps nativos, sem deixar o
gráfico feio**. Frame Generation ajuda na fluidez, mas não conta como fps
nativo. Baixar qualidade é paliativo temporário, nunca a solução.

![Launcher BIGBIG](docs/images/bigbig-launcher.png)

*Preview fiel do launcher BIGBIG V2.14 (INÍCIO · GRÁFICO · CONTROLES ·
JOGO E MOD · SUPORTE/APOIO).*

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

- **Launcher 100% próprio**, profissional e clean: INÍCIO, GRÁFICO,
  CONTROLES, JOGO E MOD, SUPORTE/APOIO. JOGAR sempre visível, LivePix acima
  dele, Atualizações ao lado do idioma, sliders próprios, avançado escondido
  atrás de abertura explícita. Neon rosa/laranja/azul discreto, sem copiar
  o visual de nenhum outro launcher.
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

## Estado atual (V2.14)

- Textura cerca de **80%** pelo teste dirigindo; placeholder e borrão
  melhoraram muito, ainda não acabaram. **Só vira V3 quando a textura de
  carros, terreno e humanos estiver corrigida dirigindo**, sem perder fps.
- Sessão de referência V2.11: mundo a **32,7 fps nativos** (mediana das
  janelas), P95 de frame 38,7 ms; no trecho pesado comparável, 29,3 fps e
  P95 42,3 ms. Detile GPU preparado subiu de 3,5% para **11,3%** dos mips.
  Números completos e ressalvas em [docs/BIGBIG-LOGS.md](docs/BIGBIG-LOGS.md).
- Gargalos restantes conhecidos: tail do detile, cauda de preparing no
  trecho pesado e hitch de textura.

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

1. Baixe o zip da [release mais recente](https://github.com/tomazdih-svg/BigBig/releases)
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

- [CHANGELOG.md](CHANGELOG.md) — histórico de versões do BIGBIG (V2.0 → V2.14)
- [docs/BIGBIG-NOTAS.md](docs/BIGBIG-NOTAS.md) — notas de melhoria e decisões
- [docs/BIGBIG-LOGS.md](docs/BIGBIG-LOGS.md) — logs resumidos e medições
- [docs/bigbig-update.md](docs/bigbig-update.md) — como o update próprio funciona
- [docs/bigbig-versioning.pt-BR.md](docs/bigbig-versioning.pt-BR.md) — regra de versionamento
- [docs/DOCS.pt-BR.md](docs/DOCS.pt-BR.md) - índice da documentação (pt-BR e inglês)

A documentação técnica herdada da base (controles, variáveis de ambiente,
cache de shaders etc.) continua em `docs/`, com os créditos de origem.
