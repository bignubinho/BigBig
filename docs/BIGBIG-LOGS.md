# BIGBIG — logs resumidos

**Português (Brasil)** · [English](BIGBIG-LOGS.en.md)

Números de sessões reais de teste dirigindo, resumidos sem dado pessoal.
Não são A/B de laboratório: cena, rota e configuração mudam entre sessões,
e cada tabela diz a ressalva. Frame Generation ligado não conta como fps
nativo; os fps abaixo são nativos.

> **Versão atual publicada: V4.06** (launcher da V4.05 mantido
> congelado, aprovado). Cada seção abaixo é datada pela versão da
> sessão: números da V2.11/V2.7 são históricos e **não** descrevem a
> V4.06. Não compare versões diferentes como se fossem a mesma build.

## Sessão V4.03 (log de 16/12/2026, base da V4.04)

- Upload depois de aceito pousa em no máximo 1 frame; a espera é na
  fila antes da cópia: o teto de drain de 12 MiB adiou 13.358 eventos
  de grupo, 1.097 visíveis na tela.
- Kept mips saturado no teto de 2.048 MiB; VRAM registrada em
  11,6/13,7 GB do orçamento.
- Correção da V4.04 é opt-in desligada por padrão
  (`CLANCY_DRAIN_VISIBLE_EXTRA_MB`); nenhum ganho declarado sem A/B na
  mesma rota sem Frame Generation.

## V4.06 publicada (sem número novo declarado)

- Células A/B opt-in **OFF por padrão** no launcher: drain visível
  +12 MiB, contadores de diagnóstico mip-gap/census/drain-stats, detile
  job-list+grupo e kernel heap C++ sombra (K0); mais o contador
  DirectSlab honesto. Launcher da V4.05 mantido congelado.
- Massinha **não** resolvida: vale o quadro da sessão V4.03 acima
  (13.358 grupos adiados na fila pré-cópia, 1.097 visíveis; kept
  saturado em ~2.048 MiB).
- Próxima medição, nesta ordem: baseline só com contadores, depois A/B
  do drain visível, um fator por vez, mesma rota, sem Frame Generation,
  com o Diego dirigindo. Até lá, nenhum fps/ms da V4.06 é declarado.

## V2.11 contra V2.7 (sessão de referência)

Config V2.11: Series X, 2560×1440, FSR Ultra Quality, XeSS FG 2x, textura
full, stream budget default, upgrades 20, pedestres 100%, tráfego 75%.

| Métrica (mediana das janelas de mundo) | V2.11 | V2.7 |
|---|---|---|
| fps nativo | **32,7** | 27,9 |
| ms/frame | **30,6** | 35,7 |
| frame mediana / P95 / P99 | **29,0 / 38,7 / 43,9 ms** | 33,9 / 45,1 / 55,0 ms |
| preparing | **3,9 ms** | 4,6 ms |
| draws/frame | 4.942 | 7.947 |
| GPU busy | 96% | 91% |
| VRAM | ~9,7 GB | ~10,1 GB |

**Ressalva central:** os draws caíram 38% (cena mais leve + tráfego em 75%).
No trecho pesado comparável (7.296 draws): **29,3 fps, P95 42,3 ms** —
ganho real de ~+1,4 fps e −2,8 ms de P95, não os +4,8 fps da mediana geral.
A cauda de preparing no pesado não sumiu.

## Detile GPU: o ganho claro do detile largo

| | V2.11 (wide) | V2.7 |
|---|---|---|
| mips preparados na GPU | **11,28%** (88.647/786.000) | 3,52% |
| preparados por segundo | ~180/s | ~122/s |
| recusas no-scratch | **354** (83,8 MiB) | 3.619 (1.241,9 MiB) |

Recusas restantes: tail 73,2% e small 15,3% das tentativas. Tail é o alvo
da próxima etapa; small já caiu muito em bytes.

## Drain, fila, admissão

- Drain orçado (2 ms) + teto 4 MB + prioridade: take+drain mediano de
  28 µs/submissão, fila praticamente zero.
- Make-ahead trabalhando: thread early fez 126.950 texturas contra 67.274
  do drain na sessão.
- Admissão: pico do pool 3.257 MB de 6.236 MB, **zero recusas**. Pool e
  VRAM não são o teto.
- Store zlib ativo, mas sem contador de hits no log: ganho não mensurável
  nessa sessão. Falta instrumentação — registrado, não inventado.

## Engasgo

- V2.7: P95 45,1 ms / P99 55,0 ms, preparing com cauda até 9,5 ms —
  travadinha de cauda larga repetida, não hitch isolado.
- V2.11: 73 long frames na sessão (mediana 84 ms; extremos são transições),
  "sending textures" ainda é a maior fatia nomeada. Textura segue sendo a
  cauda, mesmo com drain orçado.

## Marcos anteriores

- **Thin lists (V2.1)**: +4–5 fps dirigindo, screenshot a 29 fps nativos
  com FG 57. Textura ainda péssima na época — fps e textura são frentes
  separadas.
- **Pool native (V2.3)**: 2,65 GB usados de 6.236 MB, zero recusas.
  Hipótese do pool como teto morreu com prova.
- **V2.0 pipelines residentes**: commit privado 17,4 GB, VRAM até 11 GB,
  18–21 fps dirigindo. Corrigido no V2.1 (disco sem residência).
- **Oficial 1.8.3 de referência**: mundo tipicamente 25–27 fps nativos,
  preparing 1,8–4,0 ms, GPU 78–91%, VRAM 8,6–9,9 GB. Gargalo: CPU do título
  gravando milhares de draws + GPU já alta; não é cache nem heap.
- **Meta**: 35 fps = 28,6 ms/frame. Do trecho pesado histórico da
  V2.11 (29,3 fps), faltavam ~5 ms de parede — nenhuma peça sozinha
  faz isso; benchmark datado, não é o número da V4.06.
