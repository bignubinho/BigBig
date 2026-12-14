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

Três gerações até acertar: retrô 16-bit (rejeitado), clean genérico
(rejeitado por parecer o frontend original), original neon (deformado,
corrigido) e o profissional clean atual — INÍCIO, GRÁFICO, CONTROLES,
JOGO E MOD, SUPORTE/APOIO, grafite neutro, neon discreto, JOGAR dominante,
LivePix acima dele, Atualizações ao lado do idioma. Referência de UX
(Steam/Xbox/Riot: navegação simples, zonas claras), sem copiar ninguém.
Tudo que porta tem que ser funcional: sem botão morto.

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

## Fila conhecida

- Etapa B do detile (tail): probe isolado antes de portar qualquer coisa.
- Pacote seletivo das versões novas do Clancy, um item por commit.
- A/B async compute e fast-FP visual, um fator por vez, FG desligado na
  medição nativa.
- Residência assíncrona em fatias, atrás de flag desligada.
- Switches Ultimate Edition / Vice City Pack / Store IDs funcionais.
- Só vira V3 com textura corrigida dirigindo.
