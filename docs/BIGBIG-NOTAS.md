# BIGBIG — notas de melhoria

**Português (Brasil)** · [English](BIGBIG-NOTAS.en.md)

Decisões, achados e o porquê de cada peça. Medição sempre no mesmo PC
(RX 9070 16 GB + Ryzen 5 5600 + 32 GB DDR4-3200, 2560×1440) e, quando dá,
na mesma rota de carro. Critério de aceite: peça que ganha menos de 0,5 ms
na mediana e menos de 2 ms no P95 sai ou fica desligada; peça que ganha fps
deixando o jogo feio também sai.

## O problema central: textura dirigindo

Carro placeholder branco, placa e outdoor borrados, chão sem nitidez em alta
velocidade. Não é asset faltando nem motion blur (já desligado no data, com
prova). É admissão e vazão: demanda de streaming acima do que a camada
entrega por frame, com preparing serial e drain sem teto disputando CPU com
o título num 6 núcleos.

O que atacou de verdade, em ordem de evidência:

1. **Thin/deferred lists** — +4–5 fps medidos. Fica ligado.
2. **Secondary bias do upscaler** — o bias que o título escreve era
   descartado; corrigido com clamp. Não empilhar mip bias automático por
   cima: dobraria o bias, com shimmer e mais demanda.
3. **Anisotropia 16x** — piso opt-in; chão e placa ganharam nitidez.
4. **Filled levels em release** — era no-op em release por bug; corrigido
   no V2.5. Antes disso, nunca tinha ajudado.
5. **Drain com teto, prioridade e orçamento de tempo** — 4 MB + prioridade
   + 2 ms. A travadinha era cauda larga repetida, não hitch isolado.
6. **Detile GPU largo** — aceitava só 3,5% dos mips; com scratch 4×16 MiB,
   array 2D e limiar small menor, subiu para 11,3% e o no-scratch despencou.
   Tail e small seguem dominando as recusas (alvo da próxima etapa).
7. **Early textures (make-ahead)** — thread dedicada faz a textura à frente
   do drain; no log, fez quase o dobro de texturas que o drain.
8. **Streaming loads + store zlib** — mip não enviado lido de memória upload;
   pedido só-zlib repetido entra no store decodificado em vez de inflar de
   novo a cada leitura.

## Hipóteses que morreram com evidência

- **Pool de streaming como teto**: contadores mostraram 2,6 GB usados de
  6,2 GB e zero recusas. Não era o teto.
- **Menos workers**: gravação 8→6, tradutoras 6→4 e mips read pool juntos
  pioraram fps e textura (V2.4). Revertido; não repetir sem evidência nova.
- **Sharpening alto**: 0,6 piorou fps sem resolver borrão; sharpening no
  máximo é confusor de A/B, teto de teste 0,2.
- **Pipelines todas residentes**: commit privado de 17,4 GB e espera de GPU
  alta derrubaram o fps (V2.0). Compilar e guardar no disco, sem residência.
- **Baixar shaders de novo**: cache quente e manifesto reusando blobs sem
  compilar do zero. Placeholder é admissão/vazão, não shader faltando.
- **RAM**: kits mistos a 2400 MT/s seguravam o teto; 2×16 GB em dual
  channel a 3200 MT/s ajudou, mas não resolveu admissão nem upscaler.

## Launcher

Várias gerações até acertar: retrô 16-bit (rejeitado), clean genérico
(rejeitado por parecer o frontend original), neon (deformado, corrigido),
profissional clean (V2.14, preview histórico no README) e o atual da
**V4.05**, aprovado e congelado e mantido na **V4.06 publicada**: hero
grande com arte procedural nossa, cards Quality iguais em uma linha,
prontidão real, INÍCIO, GRÁFICO, CONTROLES, JOGO E MOD, SUPORTE/APOIO,
JOGAR único no hero, LivePix, Atualizações ao lado do idioma e
persistência corrigida na V4.03. Tudo que porta tem que ser funcional:
sem botão morto; nada ligado por padrão sem custo visível.

## V4.06: células A/B, sem ganho declarado

Opt-in e **OFF por padrão** no launcher: drain visível +12 MiB,
contadores de diagnóstico mip-gap/census/drain-stats, detile
job-list+grupo e kernel heap C++ sombra (K0); mais o contador
DirectSlab honesto. Massinha **não** resolvida: no log da V4.03, a fila
pré-cópia adiou 13.358 grupos (1.097 visíveis) e o kept saturou em
~2.048 MiB. Nenhum ganho sem A/B na mesma rota, sem Frame Generation,
com o Diego dirigindo.

## Densidade populacional

Port seletivo do mecanismo do Clancy 1.8.5: pedestres e tráfego em
25/50/75/100%, padrão 100%, launcher e F10 ao vivo. Upstream mediu ~12%
mais quadros em 25% isolando CPU em 720p. Aqui é A/B declarado do usuário:
mundo mais vazio em troca de fps, nunca padrão escondido nem "correção".

## Update e publicação

Update próprio apontando só para este repositório: verifica ao abrir,
botão ao lado do idioma, instala o zip da release com SHA-256 conferido,
backup e rollback, preservando configuração, saves e cache. Nunca instala
o Clancy oficial por cima. LivePix é só a URL pública da página no código;
nenhuma chave de API no repositório — top apoiadores, quando entrar, lê uma
lista publicada por job de CI com segredo fora do código.

## Fila conhecida (roadmap prioritário, pós-V4.06)

Sem ganho inventado: cada item entra como contador/probe ou célula A/B
opt-in OFF e só vira padrão com A/B na mesma rota, sem Frame Generation,
com o Diego dirigindo.

1. **Medir primeiro**: baseline só com contadores; depois A/B do drain
   visível, um fator por vez (gate: delta de descritores = 0).
2. **Célula pelo dado**: kept **ou** teto do drain, nunca os dois
   juntos; oversubscription no Ryzen 5600; paging heartbeat/trim fora
   do lock; retry de bindless SRV; descritores em lote + CopyBatch;
   sharding.
3. **Itens avaliados (veredito)**: contador DirectStorage HLE
   (backpressure/request sizing só se saturar); log de orçamento DXGI
   como rede de segurança; Sampler Feedback só com evidência para
   reconstruir; D3D12MA só com dor medida; Zstd×GDeflate só como probe
   de cache.
4. **C++/HLSL e CPU→GPU** só onde contador + A/B provarem ganho.
   Fonte bloqueada por DMCA não se minera nem se baixa de espelho;
   peça de outro launcher só seletiva, atrás de flag/A/B, sem trocar a
   base.

Demais itens conhecidos, sem passar na frente do acima: etapa B do
detile (tail) com probe isolado, pacote seletivo das versões novas do
Clancy um item por commit, A/B async compute e fast-FP visual,
residência assíncrona em fatias atrás de flag desligada e switches
Ultimate Edition / Vice City Pack / Store IDs funcionais.
