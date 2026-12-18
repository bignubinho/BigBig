# BIGBIG — changelog

**Português (Brasil)** · [English](CHANGELOG.en.md)

Versionamento próprio: deploy comum sobe o minor (V2.1, V2.2, ...); mudança
grande sobe o major. **V3 só quando a textura de carros, terreno e humanos
estiver corrigida no teste dirigindo**, sem perder fps. Regra completa em
[docs/bigbig-versioning.md](docs/bigbig-versioning.md).

Base: Clancy oficial v1.8.3, fork lado a lado, oficial intacto como rollback.
Hardware de medição: RX 9070 16 GB + Ryzen 5 5600 + 32 GB DDR4-3200,
2560×1440. Meta: tudo no full, 35 fps nativos, sem gráfico feio.

## V4.40 - juiz preparing fino bind/descriptor (P0-3)

- **So contadores, desligado para jogar**: celula nova
  Medir bind/descriptor (`draw_times`, OFF), sozinha na sessao
  de medicao -- nunca junto dos contadores de diagnostico
  (o rdtsc por bind contaminaria o `submit_split`), do Heap
  rapido, dos Pacotes de desenho nem do censo de lock. Linha
  nova `draw times v1` por quadro: tabelas, entradas olhadas/
  feitas (buffers entre elas), esperas do lock do heap de
  descriptors, asks readable e binds por lista (tabelas,
  dropped), com ms de cada span. Spans aninhados declarados
  (`nested=declared`): o externo e a massa, os internos so
  nomeiam o dono, nunca somar como disjuntos. Sem binds na
  janela, diz `na`, nunca zero medido.
- **Nenhum comportamento novo, nenhum ganho declarado**:
  desligado, nenhum relogio e lido (um load de flag por
  sitio) e o caminho de jogar e bit a bit; ligado, so conta,
  e o ms vale como teto (medir perturba o preparo). E o juiz
  P0-3 do nucleo novo: bind/descriptor so entra na fila com
  massa acima do limiar pre-registrado no denso, em sessao
  separada, mesma rota aquecida, FG desligado para medir, um
  fator por vez. Sem enforce, sem HLSL/C++ (o span e CPU do
  host). Impacto: NAO QUANTIFICAVEL SEM BENCHMARK.

## V4.39 - juizes TLAS completo e kept tempo-no-teto (P0-2)

- **So contadores, desligado para jogar**: duas celulas existentes,
  OFF, em sessoes separadas, nunca as duas juntas.
  `tlas_reuse_stats` ganha a linha `tlas build v1`:
  build/update/refit por classe (top/bottom/rehydrate; o refit de
  TLAS nao some mais dentro dos tops), instancias/geometrias,
  bytes de destino/scratch e a CPU do host para gravar o lote,
  separada do loop que grava os builds. Janela de minuto
  declarada (`window=minute`): nao e ms/quadro.
- `queue_ram_stats` ganha o tempo-no-teto do kept-mips na linha
  `queue ram v1`: % do tempo amostrado a >=95% e >=100% do teto,
  baldes crus, maior episodio, e `gap` (sem amostra fresca) e
  sem-teto separados, nunca contados como folga. Sem amostra,
  diz `na`, nunca zero medido.
- **Nenhum comportamento novo, nenhum ganho declarado**:
  desligado, nenhum relogio e lido e o integrador nem e chamado;
  ligado, so conta. E o juiz P0-2 do nucleo novo: reuse/refit de
  TLAS e politica de kept so entram na fila com massa acima do
  limiar pre-registrado, em sessao separada, mesma rota
  aquecida, FG desligado para medir, um fator por vez. Impacto:
  NAO QUANTIFICAVEL SEM BENCHMARK.

## V4.38 - juiz do lock de submissao e censo de submits completo

- **So contadores, desligado para jogar**: a celula existente
  Contar passes e submissoes (`pass_submit_census`, OFF para
  jogar, diagnostico declarado) passa a medir espera e posse
  do lock de submissao por chamador (titulo atrasado, proprio/
  FG, sincrono, settle e try-lock), com a posse contada ate o
  drop no chamador - o join depois do submit entra na conta,
  nao fica de fora. Linha nova `lock census v1` com media,
  maximo e cauda por baldes; janela agregada nao tem P95
  honesto e a linha nao promete um.
- **Censo de submits fechado no host**: os sitios que
  existiam declarados e nunca contavam (pre-send single,
  grupos do titulo, card dirty/copies) e a cauda `send_lists`
  agora contam; a linha ganha `exec_total_host`,
  `lists_per_exec`, `coalesced_saved` e `coalesce_ratio`
  (`n/a` sem flush, nunca zero medido). Correcao do censo de
  copy runs: contava dobrado no caminho com barreira e nao
  contava no fallback. Executes de outros modulos (detile,
  DLSS, RT) ficam fora do total e o nome diz isso.
- **Nenhum comportamento novo, nenhum ganho declarado**:
  desligado, nenhum relogio e lido; ligado, so conta. E o
  juiz P0-1 do nucleo novo: massa do lock e do coalesce so
  decide redesenho depois de sessao separada, mesma rota
  aquecida, FG desligado para medir, um fator por vez.
  Impacto: NAO QUANTIFICAVEL SEM BENCHMARK.
- **Executaveis padrao de volta**: o build padrao substitui
  o x86-64-v3 que estava instalado para o A/B. O v3 nao foi
  promovido: o sanduiche ficou incompleto e contaminado
  (FG ligado, rota/duracao diferentes, crash de GPU na volta
  padrao e crash-guard/DRED/slab diferentes na volta v3) e
  nao bateu o limiar pre-registrado no recorte denso.

## V4.37 - FSR Equilibrado no preset jogavel

- **Card Fim de semana jogavel corrigido**: FSR Performance foi
  rejeitado no teste visual (imagem feia para jogar), entao o
  preset usa **FSR Equilibrado (~58% por eixo)** como piso
  visual aceitavel. Textura continua cheia, densidade 50/50,
  RT no minimo completo (nao e RT desligado), XeSS 2x para
  jogar, leitores 4/4, registro de streaming ligado e
  diagnosticos desligados. Diff nomeado, backup e Desfazer
  exato continuam. Sem promessa de FPS: ganho so em A/B na
  mesma rota aquecida, Frame Generation desligado para medir,
  um fator por vez.

## V4.36 - fim de semana jogavel e build v3 separado

- **Card Fim de semana jogavel** (o antigo Performance, mesmo
  id): o combo leve completo para jogar num clique so, com o
  diff nomeado antes e Desfazer exato. FSR Performance (~50%
  por eixo, imagem mais leve), textura cheia, vsync desligado,
  RT no minimo completo (nao e RT desligado), metade da
  multidao e do trafego, leitores 4/4, XeSS 2x para jogar,
  registro de streaming ligado e diagnosticos de teste
  desligados (pacotes de desenho e heap rapido, so contam).
  Sem promessa de FPS: a geracao apresenta quadros, nao sobe a
  base. Outro card volta imagem, densidade e RT; XeSS, registro
  e leitores ficam, e o Desfazer volta o ini anterior exato.
- **Build x86-64-v3 separado e marcado**: o mesmo codigo
  compilado com `target-cpu=x86-64-v3` + LTO fat sai como
  `BIGBIG-V4.36-x86-64-v3.zip`, opcao para CPU com AVX2
  (x86-64-v3), nunca o padrao. O zip normal
  `BIGBIG-V4.36.zip` continua o compativel e e o unico que o
  atualizador instala (nome exato preferido, mesmo com o v3
  listado primeiro). Sem PGO junto e sem ganho declarado: o v3
  so vira padrao, se virar, depois de A/B na mesma rota, sem
  frame generation, um fator por vez.
- Textos do card nos 11 idiomas; nenhum preset novo toca
  resolucao de saida, `extra`, pastas ou saves.

## V4.35 - juizes da massinha, censo de pacotes e ultima sessao

- **Registro de streaming com interruptor + pressao do titulo**:
  o `CLANCY_STREAM_LOG` que ja existia vira interruptor no
  Avancado (ligado na instalacao, desligavel) e a linha de
  minuto passa a amostrar, em release, o estado do proprio
  jogo: quadros sem textura (starved), quadros sob pressao e
  a reserva. So leitura, nada muda no jogo. E o estagio 0 da
  pergunta do stream-pool-calm: primeiro medir se a pressao
  fica alta depois do pico, so depois pensar em acalmar.
- **Censo de pacotes de desenho (so conta)**: seletor novo
  Desligado|Só contar, desligado para jogar (diagnostico).
  Conta quantos desenhos seguidos iguais dariam para juntar
  num pacote so, com motivos de quebra, histograma e
  `unknown` obrigatorio em 0. Nenhum ExecuteIndirect novo,
  nenhum enforce: `on` editado a mao coage para so contar e
  registra. Sessao de medicao propria, sozinho, sem empilhar
  com o Heap rapido.
- **Cartao Ultima sessao na Jogar** (ideia do Bogdy Launcher
  2.1.0, reimplementada; ver NOTICE): recolhido, FPS base no
  titulo, 1% low, p95 e configuracao gravada. Geracao de
  quadros aparece como modo, nunca multiplicada. Comparacao
  com a sessao anterior so quando nada da configuracao
  divergiu; divergiu, nomeia o que mudou e nao compara.
  Sessao livre, nao e benchmark. O x esconde aquela sessao,
  o interruptor no Avancado esconde o cartao, e o botao de
  voltar versao reusa o rollback que ja existia. O
  `session.txt` agora e gravado tambem com o cartao ligado,
  mesmo sem o relatorio de sessao.
- **Pacote A/B da massinha/flicker documentado, sem padrao
  cego**: contadores identicos nos dois lados (antiflash,
  tempo-ate-visivel, detile bytes, diag, stream log), um
  fator por vez, na ordem XeSS off, vsync on, FSR Quality,
  mip_bias off, texture_upgrades, night barrier off,
  barrier_batch off, rt_reduced off, governador por ultimo.
  Nenhum padrao novo foi ligado por chute.
- Fora desta versao, de proposito: enforce do Heap rapido,
  ExecuteIndirect, RT off fingido, port preventivo do Jaxe.7
  e o build x86-64-v3 (segue isolado, sem promover).
- Nenhum ganho de FPS declarado: contadores e leitura. Quem
  decide FPS e a mesma rota aquecida, sem frame generation,
  Diego dirigindo e avisando "terminei".

## V4.34 - ajuste fino: tela honesta, minidump unico e janela leve

- **Geracao de quadros honesta sem a suite**: inspector, barra e
  capa mostravam "XeSS 6x (AMD-NR)" mesmo sem a suite baixada,
  quando o jogo abre no XeSS 2x nativo. Agora mostram o que vai
  rodar, com "suite nao baixada" ao lado.
- **Minidump unico**: o interruptor em Correcoes so mudava o ini e
  nao armava/desarmava o Windows; agora Correcoes e Avancado usam
  o mesmo card, com o interruptor voltando se o Windows recusar.
- **Janela leve**: o estado "pronto" (inspector/barra/capa), os
  avisos de Graficos que liam o settings.ini inteiro e a lista de
  monitores nao tocam mais o disco a cada frame (cache de 2 s;
  PLAY e Preparar leem fresco). Sem mudanca de comportamento.
- **Ritmo e governador nomeados**: o aviso de ritmo pausado sob
  XeSS agora usa o mesmo criterio do ambiente (multiplicador da
  suite 5x/6x nao pausa o ritmo), e o aviso do governador em
  shadow aparece tambem junto do interruptor no Avancado, nos
  11 idiomas.
- **Conflitos nomeados**: pipeline 1+4 ligados (o 4 vence) e loja
  zlib forcando cache de 32 GB sobre o seletor ganham aviso no
  Avancado, nos 11 idiomas. Precedencia igual, nada silencioso.
- **prompts_version conferido**: ja estava nos padroes (como
  constante); teste de regressao trava Xbox sobrevivendo a
  reinicios.
- Nenhum ganho de FPS declarado: ajuste de launcher, sem mudanca
  de motor. Quem decide FPS e a mesma rota aquecida, sem frame
  generation, Diego dirigindo e avisando "terminei".

## V4.33 - correcao da regressao V4.32: leitores de volta a 4/4, FSR do combo e DRED fora do jogar

- **Leitores de volta a 4/4 no card Performance**: a V4.32 pos
  DirectStorage 12 e ajudantes 6 no combo e a sessao de carro do
  Diego regrediu (denso 22,12 FPS/45,18 ms contra 26,10/38,30 na
  V4.31 comparavel; preparing e heap subindo, placa esperando a
  CPU). O card volta a 4/4; 12/6 continuam opcao manual nos
  seletores do Avancado para A/B, nao padrao. Nao e A/B congelado:
  culpado unico nao provado, rollback e a aposta nomeada.
- **FSR do combo persistido**: o card Performance grava FSR
  Performance e o deploy deixa a configuracao efetiva assim (a
  sessao da V4.32 rodou FSR Quality, divergencia do combo). Quem
  preferir imagem volta no card Equilibrado ou no seletor; o selo
  ATIVO do card desarma se o valor mudar, sem fingir.
- **DRED fora do baseline de jogar**: interruptor novo no
  Avancado, desligado. Ligar so numa sessao de diagnostico de
  falha da placa; desligado mantem o diagnostico automatico apos
  falha. O `CLANCY_D3D12_DRED=1` manual sai do extra no deploy.
- **Mantidos**: RT no minimo completo (nao e desligado),
  `ds_priority` ligado e desligavel para A/B, heap delta so
  contando desligado para jogar.
- **Build x86-64-v3 + LTO fat**: avaliado em A/B isolado, sem
  misturar com este rollback na mesma declaracao de ganho. Nao
  vira padrao publico sem requisito minimo ou dois builds (CPU
  antiga sem AVX2 nao roda). Impacto sem benchmark: nao
  quantificavel.
- Nenhum ganho de FPS declarado: quem decide e a mesma rota
  aquecida, sem frame generation, Diego dirigindo e avisando
  "terminei".

## V4.32 - config efetiva de verdade, RT no mínimo completo e heap só contando

- **O card Performance agora é o combo inteiro**: além do combo
  leve da V4.31, aplicar o card põe os leitores em 12/6
  (DirectStorage 12, ajudantes de tradução 6) e RT no mínimo
  completo. Antes o card deixava os leitores em 4/4 e a sessão
  rodava outra configuração que a prometida. A janela de aplicar
  mostra cada chave; voltar é outro card ou Desfazer (os
  leitores ficam, ajuste nos seletores do Avançado).
- **RT no mínimo completo, sem fingir desligado**: o interruptor
  agora baixa também sombras do ray tracing, estrutura (BVH) e
  espelho para o piso, junto de luz do ambiente, reflexo e
  sombra das luzes. Não existe RT totalmente desligado neste
  jogo — a escala dele não tem "off" — e o nome diz isso.
  Religar continua num clique.
- **Leitura do disco sem esperar atrás do jogo**: interruptor
  novo no Avançado, ligado. Os leitores já rodavam em prioridade
  normal desde a V3.6 (a peça do Clancy 1.9.9, conferida: aqui
  já era equivalente); agora o valor real aparece no launcher e
  desligar volta à fila antiga para comparar.
- **Heap rápido (teste, só conta)**: tecnologia própria em
  sombra — só conta no registro o que muda a cada quadro e
  quantas cópias daria para pular/reaproveitar, sem mudar o
  gráfico. Desligado para jogar (diagnóstico custa um pouco);
  ligue em "Só contar" só na sessão de medição.
- **Duplicação neural corrigida na raiz**: seis chaves do bloco
  neural eram escritas duas vezes no launcher.ini a cada salvar;
  a lista tinha o bloco duplicado. Corrigido com teste que trava
  qualquer chave repetida.
- Nenhum ganho de FPS declarado: vale o teste dirigindo na mesma
  rota, geração de quadros desligada para medir o nativo, e o
  "terminei" para ler o registro. Quadro gerado (XeSS 2x/3x) não
  é FPS nativo.

## V4.31 - capa limpa, combo leve Performance e leitores até 12

- **Capa limpa**: hero com uma linha de status, cards de imagem
  compactos com selo "Recomendado" pela memória da placa, e o
  resto (pasta do jogo, perfis, preparar shaders, status) em
  "Mais opções", que abre sozinho quando falta algo para jogar.
  Nenhuma função saiu; aplicar segue com diferença, backup e
  Desfazer.
- **Performance virou o combo leve** (a configuração que fez o
  Bogdy parecer mais gostoso, sem mágica de motor): FSR
  Performance, textura cheia, vsync desligado, ray tracing
  reduzido ligado, grupos de qualidade e ultra desligados e
  metade da multidão e do tráfego. A janela de aplicar mostra
  cada chave que muda; voltar é um clique em outro card (que
  religa a densidade cheia e desliga o RT reduzido) ou Desfazer,
  que restaura as escolhas exatas. Nenhum card liga célula de
  motor.
- **Leitores de arquivo (DirectStorage) até 12** e **ajudantes
  de tradução fixos em 6** nos seletores do Avançado, desligados
  por padrão como antes. O valor que rodou já vai ao log
  (`dstorage: workers started`); um valor manual no `extra`
  continua tendo a última palavra, e a célula vencendo o preset
  aparece nomeada na página.
- Fora, nomeado: heap direto em VRAM mapeada e guard de VRAM
  enforce são trabalho grande e ficam para a próxima versão,
  com plano e prova definidos; thread principal com núcleo
  próprio não entrou (o placement atual não tem esse modo e
  afinidade errada piora). Nenhum ganho de FPS declarado: vale o
  teste dirigindo na mesma área, com geração de quadros
  desligada para medir o nativo.

## V4.29 - launcher novo estilo Jaxe, Frame Warp e Dynamic MFG

- **Launcher refeito (réplica do Jaxe, cores do BIGBIG)**: menu
  lateral com busca e 13 áreas (Jogar, Gráficos, Detalhe, Geração
  de quadros, Neural (AMD), Frame Warp, Controles, Mods, Sistema,
  Ferramentas, Novidades, Correções e Avançado), painel da direita
  sempre visível com o resumo do que vai rodar e barra de baixo
  com um único botão JOGAR. Ideia e desenho do Jaxe (GPL-3.0),
  código nosso; crédito no NOTICE, nenhum código ou binário do
  Jaxe copiado.
- **Geração de quadros num seletor só**: desligado, FSR 2×,
  MVFG 2×/3×/4×, DLSS conforme a placa, XeSS 2×, XeSS 3×/4×
  (OptiScaler), XeSS 5×/6× (AMD-NR) e FSR 2× pela suite, cada
  entrada da suite com o selo "suite baixada" ou "suite não
  baixada". O resumo mostra a geração efetiva: XeSS 6× aparece
  como 6×, não como 2×.
- **Neural (AMD) limpo**: selos bem visíveis do que já está
  baixado e do que falta (suite, Mochi, XeSS, programa do autor,
  pesos, ajudante) e um botão principal que diz o próximo passo.
- **Frame Warp nativo**: mostra a virada da câmera um pouco
  antes, para o giro parecer responder mais rápido. Não é FPS:
  é atraso de giro. Controles na área Frame Warp do launcher e
  ao vivo no F10 (o F9 continua igual). Com geração de quadros
  ele pode pausar, conforme a opção "usar junto com geração";
  com geração Streamline ele pausa e o F9 diz o motivo.
- **Dynamic MFG**: a suite ajusta sozinha o multiplicador para
  tentar segurar um alvo de FPS (automático ou 60 a 240),
  contando os quadros gerados. Só funciona com o XeSS da suite;
  sem a suite baixada não faz nada.
- **Fora, nomeado**: o ANR do Jaxe não entrou (é outro caminho
  externo, sem base testada aqui); o Neural não entra no F10
  (mexe no launcher e vale no próximo abrir); o Frame Warp com
  geração Streamline pausa em vez de fingir que gira.
- Nenhum ganho de FPS declarado: o desenho novo e o Frame Warp
  precisam do teste dirigindo na mesma área.

## V4.30 - menos engasgo e correções visuais (ideias do Bogdy 2.6.0)

- **Janelas acesas à noite sem piscar (só AMD)**: depois de
  calcular quais janelas estão acesas, o jogo agora espera essa
  conta terminar antes de desenhar a luz — contra a piscada das
  janelas e luzes de prédio à noite. Interruptor no Avançado
  ("Janelas acesas à noite sem piscar (AMD)"), ligado e
  desligável; em placa que não é AMD não faz nada. O registro
  conta quantas vezes a conta rodou e quantas esperas entraram
  (`night barrier v1`), para o teste noturno comparar ligado e
  desligado na mesma área. É hipótese em teste, não correção
  provada, e nenhum ganho de FPS é declarado.
- **Guardar textura por uso virou interruptor**: textura guardada
  que nunca foi reusada sai primeiro da memória e a que já foi
  reusada fica protegida — já estava ligado escondido no ajuste
  manual, agora é o interruptor "Guardar textura por uso" no
  Avançado, ligado e desligável, sem duas fontes mandando.
- **Proteção pós-falha segura também o reaproveitar espaço
  livre**: nas 3 aberturas protegidas depois que a placa ou o
  driver para, o reaproveitamento de espaço de cópias também
  fica desligado, junto dos ajustes arriscados que já ficavam.
- **Entrada sem entidade não derruba mais**: uma entrada da
  lista de instâncias sem entidade podia fazer o jogo ler
  endereço inválido ao montar o aviso de objeto não segurado;
  agora é contada no registro (junto das entradas puladas com
  objeto não segurado, sem spam) e nunca lida.
- **XeSS não recebe nitidez, e agora está escrito**: o F10 e o
  launcher dizem que a nitidez do upscaler vale só para FSR e
  DLSS; com XeSS ela não é aplicada.
- **Aviso de memória da placa ocupada**: se outro programa
  estiver usando mais de 1 GB da memória da placa, o Início
  avisa o nome e quanto (e o preflight registra). Só avisa,
  não bloqueia o Play; interruptor no Avançado, ligado e
  desligável.
- Crédito das ideias ao Bogdy 2.6.0 no NOTICE; nenhum código
  do Bogdy foi lido ou copiado, tudo reimplementado no nosso.

## V4.28 - proteção depois que a placa de vídeo para

- **Proteção pós-falha (ideia do Bogdy 2.6.0, código nosso)**:
  depois que a placa de vídeo ou o driver para (o registro de
  falha que o launcher já lê), as próximas 3 aberturas mantêm
  desligados os ajustes arriscados — detile em grupo, computação
  assíncrona, blocos dinâmicos, medição pesada de GPU, F16 nativo
  e o teste sem acertos — mesmo se o ajuste manual ligar. Qualidade
  da imagem, textura e geração de quadros não baixam escondido.
  Interruptor no Avançado ("Proteção depois que a placa de vídeo
  para"), ligado nesta instalação e desligável; desligar cancela
  na hora. O Avançado mostra quantas aberturas protegidas faltam,
  o aviso de ajustes nomeia cada ajuste segurado e o relatório da
  sessão registra a proteção. Falha antiga já vista não rearma.
  Nenhum ganho de FPS declarado: é proteção contra repetir a
  falha, não velocidade. Crédito da ideia ao Bogdy no NOTICE;
  nenhum código do Bogdy 2.6.0 foi lido ou copiado.

## V4.27 - paridade Jaxe: neural corrigido e aba AMD separada

- **Neural externo corrigido**: a escala da rede agora vai como
  fração (1.0/0.85/0.67); antes ia 100/85/67 e a rede trabalhava
  numa escala absurda. O ajudante da suite agora copia também as
  pastas que faltavam (`dlssnr-amd`, `FSR4Fast`, companheiros),
  de forma incremental (só o que mudou; a primeira vez pode copiar
  cerca de 1 GB), com manifesto e volta atrás em falha, preservando
  os pesos gerados. Desligar remove só o que é nosso e não mudou.
- **Multiplicador honesto**: 3x-6x só é pedido sem teto quando o
  ajudante está realmente instalado ao lado do jogo; sem ele, volta
  para 2x e o registro diz o multiplicador que rodou. O F9 mostra
  a linha AMD NEURAL (ex. `MOCHI X4`) só como ativa se o ajudante
  carregou de verdade no processo.
- **Aba AMD separada**: estado por pacote (suite, Mochi, XeSS,
  programa do autor, pesos, ajudante), baixar/conferir por pacote,
  abrir a pasta, passo a passo dos pesos e botão para abrir o
  programa do autor — só no seu clique, com o hash conferido de
  novo; o BIGBIG nunca abre ele sozinho. Runtime (Desligado/Auto/
  Mochi), multiplicador 2x-6x e FSR 2x sincronizado com o seletor
  principal, preset e passes/escala manuais são controles
  separados: dá para ter quadros gerados sem imagem neural e o
  contrário. Pesos faltando agora avisam na aba e ao abrir.
- **Anti-Lag 2 pareado com FSR**: continua ligado com a geração
  FSR 2x e pausa só nas outras gerações. Seletor de ritmo FSR
  (Auto/Driver AMD/Próprio) na aba AMD. Ritmo uniforme avisa que
  pausa sob geração XeSS.
- **Detalhe no Gráfico**: distância do detalhe (LOD) e efeitos de
  pós pelas chaves reais do jogo (o valor do jogo não escreve
  nada), e sombras/RT/reflexo+GI altos movidos do Avançado para
  cá, mesmas chaves, sem duplicar e sem baixar qualidade escondido.
- **Correções, novidades e guia**: página de Correções no Suporte
  agrupando as correções que já existiam com interruptores reais,
  o changelog dentro do launcher, guia pesquisável de switches e
  exportar/importar configurações (com backup ao importar).
  Recomendação agora diz os motivos por escrito.
- Frame Warp nativo AMD, Dynamic MFG, ANR, ajuste automático,
  cache compartilhado e temas ficam fora nomeados, sem botão
  morto: warp AMD é trabalho de motor (só existe o Reflex NVIDIA,
  que precisa do seu arquivo), e os outros são alfa/licença de
  terceiro sem backend seguro nesta versão. Nenhum ganho de FPS é
  declarado: quadro gerado não é FPS nativo e a medição é na mesma
  rota, sem geração, dirigindo.

## V4.26 - aba AMD e neural externo (suite AMDNR, baixada do autor)

- Aba nova **AMD** entre Gráfico e Controles (Ctrl+9): os controles
  AMD num lugar só, com as mesmas chaves de sempre (nada muda no
  `launcher.ini` nem nos perfis). Vieram para ela: chão/placas
  nítidos de longe (16x), texturas distantes AMD, farol sem brilho
  quebrado, quadros gerados pela placa AMD (FSR) e raio de luz
  reduzido. Em placa que não é AMD a aba mostra o aviso e desliga
  os controles, sem sumir.
- **Anti-Lag 2** virou interruptor na aba AMD: escrito no arquivo
  do jogo a cada abrir (a mesma loja do F10, uma verdade só) e
  some da página Opções do jogo para não ter duas telas. Desliga
  sozinho enquanto a geração de quadros roda.
- **Neural externo**: integração com a suite **AMDNR by 3zwr1**
  (sobre o OptiScaler), que **não vem no pacote do BIGBIG** nem é
  distribuída por ele. O botão na aba AMD baixa os três arquivos
  oficiais do autor (suite, componente Mochi e o programa do
  autor, guardado sem executar), conferidos por SHA-256, para a
  pasta `amdnr`. Nada baixa sozinho nem ao apertar Play.
- Com o interruptor ligado, a cada abrir o launcher coloca o
  ajudante da suite ao lado do jogo (`winmm.dll` + `OptiScaler.ini`
  gerado do modelo da suite, com manifesto e SHA-256 por arquivo)
  e pede o multiplicador escolhido (3× a 6×) e o preset de
  qualidade (3/2/1 passes). Desligar remove só o que está
  inalterado; arquivo estranho no lugar ou o OptiScaler da página
  Mods instalado recusam sem sobrescrever, avisam, e o jogo abre
  sem o ajudante. Falha no meio desfaz o que foi colocado.
- Honesto: quadro gerado **não é FPS nativo** (base de 20 FPS em
  4× mostra ~80 quadros, só 20 reais, com borrão e atraso
  possíveis), cada passe neural custa placa de vídeo, o antivírus
  pode perguntar sobre o ajudante, e os **pesos da rede não vêm
  junto**: são gerados no seu PC pelo programa do autor a partir
  do seu `nvngx_dlssnr.dll`, que o BIGBIG não fornece. O registro
  do jogo diz o multiplicador que realmente rodou. Nenhum preset
  liga nada disso e nenhum ganho de FPS é declarado sem o teste
  dirigindo na mesma área densa.

## V4.25 - auditoria Jaxe: cortes baratos e contadores antes de mexer

- Avisos repetidos sem conferir à toa: a conferência
  de aviso de textura repetido só roda quando alguém
  usa a conta, e de um jeito rápido em vez de comparar
  todos com todos. A imagem não muda.
- Rota lembrada sem varrer tudo: quando a lista da
  rota enche, quem sai é escolhido olhando um pedaço
  dela (antes varria 8.192 nomes sob trava, milhões de
  comparações por minuto), e quem é usado de novo fica
  mais tempo. A imagem não muda.
- Medida da textura guardada maior: o cache já existia
  (32 por ajudante); agora guarda 128 e conta acertos
  no registro. Sem duplicar o que já tinha.
- Reservar antes de copiar para o cache: pedido
  BCPack igual ao mesmo tempo não copia o dado pronto
  de novo para o cache em disco; duplicatas evitadas
  contadas no registro. Só BCPack.
- Três contadores de diagnóstico (desligados para
  jogar, ligados no perfil de medição): listas vazias
  no envio, avisos do FSR por quadro e tabela de
  reflexo repetida no mesmo lote. Só contam; pular,
  juntar ou reaproveitar só depois do número.
- Fora, com motivo: OptiScaler/MFGUnlocker/AMD-NR
  embutidos (licença da Intel e redistribuição) e
  Frame Warp nesta versão (risco visual). Nenhum
  executável de terceiro baixado. Nenhum ganho de FPS
  declarado sem o teste na mesma área densa.

## V4.24 - centro da cidade: heap em lote, motivos de descarte e espera do join

- Por que o centro cai para 16-17 FPS: a placa espera
  (GPU 65% ocupada), quem segura é a CPU preparando o
  frame. O salto do Mandy é shader mais leve em placa
  NVIDIA limitada pela GPU; aqui o gargalo é outro.
- Heap em lote: as cópias do heap em lote vão para uma
  lista simples em vez de uma entrada por cópia no
  mapa, o passo que a sombra provou sem divergência
  (256 comparações). Se divergir ou passar do limite,
  volta sozinho ao caminho de hoje, contado no
  registro uma vez por minuto com o picked_ms.
  Interruptor no Avançado, ligado na instalação.
- Contar desenhos descartados: motivo por assinatura
  uma vez por minuto (sendo feito, recusado, sem
  tradução, construtor, desconhecido e outros),
  reconciliando com o total. Só conta; a correção vem
  pelo número, na próxima versão.
- Contar espera do join: causa da espera que sobra
  (fila com trabalhador dormindo, todos ocupados, sem
  fila), sem mexer em quem acorda. Só conta.
- Combo de jogar enxuto: diagnóstico pesado fora do
  padrão de jogo (fica no perfil de medição), juízes
  leves de um minuto mantidos. Exceção de diagnóstico
  declarada, com interruptor para religar.
- Fora, com motivo: SCAN/LICM do tradutor (retraduz
  tudo, sem prova em AMD, censo primeiro), correção de
  descarte e de join (contador primeiro). Nenhum ganho
  de FPS declarado sem o teste na mesma área densa.

## V4.23 - auditoria do Mandy 2.1.0: censo de shaders, nitidez, cache e som

- O Mandy 2.1.0 (Oreo) foi achado e auditado pela nota
  pública: o salto deles é tradução de shader mais leve
  em placa NVIDIA (AMD nem foi testada por eles), sem
  baixar qualidade. Aqui entra o que é seguro e medível
  na RX 9070, sem trocar a base e sem copiar código.
- Contar shaders substituídos: uma linha por minuto no
  registro com quantos programas o nosso código
  substitui, recusados e sem tradução. Só conta; o
  tradutor não muda até esse número dizer o tamanho do
  trabalho manual.
- Nitidez de textura em três níveis no mesmo seletor:
  original, mais nítida (o nível já em uso) e muito
  nítida, com o custo de cintilação nomeado.
- Limite do cache em disco com seletor (8/16/32/64 GB):
  dado decodificado pronto no disco, sempre sobrando
  10 GB livres. O limite é nomeado no registro.
- Som em threads próprias ganhou interruptor (já vinha
  ligado com prioridade alta).
- Card PS5 Pro (AMD) com número honesto: FSR Balanced
  é 58,8% por eixo, ~1506x847 em 1440p.
- Fora, com motivo: DLSS/Reflex/MFG são NVIDIA; o
  preset PS5 Pro deles baixa para DLSS+FG, o nosso é
  célula de medição; russo já existia; teto de 8 GB
  de cache seria regressão com 44 GB já guardados e
  disco folgado. Nenhum ganho de FPS declarado sem o
  teste dirigindo na mesma área densa.

## V4.22 - tecnologia propria: sessao comparavel, rota, governador, censo

- Sessao comparavel: arquivo irmao ao lado do CSV de
  metricas (build, console, resolucao, upscaler, geracao
  de quadros com fator, vsync, celulas efetivas e
  divergencias nomeadas) e linha de resumo no registro a
  cada minuto e no fechamento limpo. O comparador A/B
  avisa quando as sessoes diferem nisso, sem bloquear.
  O CSV nao muda.
- Rota das texturas: lista local so com codigos das
  texturas guardadas da sua rota (sem arquivo do jogo),
  contada a cada minuto. Proteger a rota na memoria
  guardada existe mas nasce desligado, esperando o
  contador mostrar que a rota cabe.
- Governador de pressao unico: uma decisao so coordena
  os cortes de memoria sob pressao, do mais barato ao
  mais caro. Nasce em sombra (so anota o que faria);
  impor age so no nivel leve e segura o governador
  antigo em sombra para nao cortar duas vezes.
- Censo de passes e envios: contadores sombra de
  desenho sem trabalho, barreiras repetidas e
  agrupamento de envios; barreira de textura identica
  repetida na mesma chamada sai uma vez, atras do lote
  de barreiras ja ligado. Interruptores honestos para
  juntar envios e enviar adiantado, que ja vinham
  ligados pelo preset, com aviso se o extra divergir.
- Detile: contador de bytes por caminho e por motivo
  (inclusive os portoes antes da placa), rotulos
  trocados corrigidos. Arena maior so com esse numero
  na mao; piso 1 e grupo seguem fora.
- Nenhum ganho de FPS declarado: contadores, sombra,
  indice e interruptores; o teste e dirigir a mesma
  area densa, avisar terminei e ler as linhas novas.

## V4.21 - tres missoes: textura, filas/memoria, cache de pipelines

- Textura: contador novo do tempo ate a textura aparecer
  nitida, etapa por etapa (decodificar, detile, admissao,
  gravacao, residencia, primeiro desenho), so no registro.
  Sombra amostrada conferindo a lista simples de copias do
  heap contra o mapa atual; contadores de toque e de espera
  do passe atras do probe existente. Nada muda no jogo.
- Filas/memoria: uma linha de contadores (pedidos/admissoes/
  recusas, governador, copias guardadas, chegada, memoria
  da placa). Interruptores honestos para descompactador
  rapido e copias guardadas (2048/1536/1024 MB); salvar em
  segundo plano existe mas nasce desligado. O preset mantem
  o governador em sombra sobre a celula de impor: agora a
  tela diz isso, sem mudar o efetivo.
- Cache de pipelines: motivo exato quando o cache nao e
  reaproveitado (inclusive pasta de driver nova), contador
  de reaproveitamento/falta por motivo, ritmo e tempo
  restante no registro, no overlay e no Preparar shaders,
  com resumo final. Levar o cache entre pastas de driver
  existe mas nasce desligado, esperando teste na placa.
- Nenhum ganho de FPS declarado: contadores, sombra e
  interruptores; o teste e dirigir a mesma area densa e
  ler as linhas novas no registro.

## V4.20 - launcher organizado: Avancado no topo

- Avancado saiu de dentro de Suporte/Apoio: agora e area
  propria na barra de cima, ao lado de Jogo e mod, sem
  painel escondido para abrir. Suporte/Apoio fica so com
  suporte, logs, saves e cache.
- Console (Series X/S) subiu para o topo do Inicio, logo
  antes dos presets de motor: a escolha numero 1 visivel
  sem rolar a pagina. Presets seguem com diff antes de
  aplicar e Desfazer; nada aplica so por abrir a tela.
- Hero aprovado mantido, F9/F10 intocados, nenhum
  comportamento de motor mudou. Nenhum ganho declarado.

## V4.19 - auditoria GPT seis frentes (imagem, CPU, GPU)

- Imagem: interruptor novo de distância do material
  detalhado (metade da escala para cheia, desligar volta
  à metade), ativado na instalação do Diego; upgrades de
  textura 10 para 20 na instalação dele. Contra a
  massinha de material, com custo de leitura/memória
  declarado no interruptor. Divergência entre launcher e
  F10 agora nomeia também distância e upgrades.
- CPU/leitura: interruptores novos para ajudantes
  dividirem o processador, desempacotar leitura de uma
  vez (recusada volta ao jeito antigo) e primeira copia
  da textura primeiro na leitura e na chegada, ativados
  com opcao de desligar. Correção: a escalada de 250 ms
  da fila de chegada não disparava sem contadores
  ligados; agora dispara. Registro diz quantos ajudantes
  de leitura subiram e de onde veio o número, e qual
  desempacotador rodou.
- Contadores novos, só registro: por que uma fila da
  placa espera a outra, programas de corte fora da cadeia
  protegida, causa do overflow de join (profundidade
  mínima e idade do fundo) e fases novas do passe de
  copias (trava, retrato, núcleo, volta, lote).
- Registro de abertura: manifesto de pipelines ausente
  agora aparece no registro normal, e o cache de efeitos
  diz os dois motivos quando os dois valem.
- Fora com motivo: fila de calculo verdadeira segue
  desligada (suspeita de fechar no carregamento), os 6
  programas de corte entram primeiro como contagem, e
  manifesto de efeitos e decisão de processo, não
  correção silenciosa.
- Nenhum ganho de FPS é declarado: o juiz e o teste
  dirigindo na mesma área densa, com o registro lido depois.

## V4.18 - pacote do ranking (Vodka, Funk, OceanDrive, Tequila, Mothercore, Dagorhir)

- Auditoria peça a peça dos builds do ranking contra o
  nosso código: o que já tínhamos equivalente não foi
  duplicado (barreira em grupo, textura da tela primeiro,
  ritmo de envio, proteção do compilador AMD e piso de
  ajudantes de leitura já estavam ativos); o que faltava
  entrou atrás de interruptor no Avançado, desligado no
  código e ativado na instalação do Diego para testar,
  sempre com opção de desligar.
- Novos: pular lista só de estado, travar cálculo gigante
  da placa, conferir textura sem travar, textura da tela
  primeiro e adiantar a esperada (interruptores próprios),
  separar textura sem travar, limpar memória em lotes,
  ritmo de quadro preciso, juntar conferências da placa,
  contar piscadas pretas no registro, proteção do
  compilador AMD visível e textura mais nítida no FSR
  (suave, sem dobrar o ajuste).
- Diagnósticos desligados e não ativados: guardar leitura
  em disco (já causou engasgo de segundos) e sem troca de
  efeito (imagem pode quebrar e os efeitos são refeitos).
- Fora com motivo: segurar textura velha contra piscada,
  pular conferência sem prova e juntar cópia com buraco
  entram primeiro como contagem/prova, não no escuro;
  código do Dagorhir não é copiado (licença) e o
  Mothercore vira a pergunta do diagnóstico acima.
- Nenhum ganho de FPS é declarado: o juiz é o teste
  dirigindo na mesma área densa, com o registro lido depois.

## V4.17 - raio de luz reduzido + diagnóstico sem acerto

- **Raio de luz reduzido** (interruptor novo no Avançado,
  desligado no código e ativado na instalação do Diego para
  testar, sempre com opção de desligar): baixa luz do
  ambiente, reflexo e sombra das luzes para o mínimo, onde
  hoje estão no padrão do jogo. Imagem mais simples e pode
  ficar mais escura; vale no próximo abrir. Desligar volta
  ao padrão do jogo. Qualidade ultra e os grupos de
  qualidade altos vencem esse mínimo.
- **Diagnóstico: raio de luz sem acerto** (interruptor novo,
  desligado e não ativado): só para medir quanto custa o
  raio de luz -- nenhum raio acerta, a imagem quebra de
  propósito e os efeitos são refeitos na primeira abertura.
  Não é para jogar.
- Nenhum ganho de FPS é declarado: o juiz é o teste
  dirigindo na mesma área densa, com o registro lido depois.

## V4.16 - pack grande: peças do 1.9.6/1.9.7 + células de CPU

- **Peças do Clancy 1.9.6/1.9.7 sem interruptor**: capacidades
  da placa no registro, geometria de raio de luz sem índice,
  uma leitura só por programa, visão recusada vira vazia,
  buffer sai da classe antes da visão gravável, amostragem
  pontual de verdade, buffers guardados para o próximo uso.
- **Interruptores novos no Avançado** (desligados no código;
  os seguros ativados na instalação do Diego para testar,
  sempre com opção de desligar): juntar avisos da placa,
  reaproveitar espaço livre, registro sem travar, conferir
  memória 1 em 16, só montar lista se precisar, sair cedo
  sem envio, quatro ajudantes de efeito, orçamento de
  textura por quadro, quadros gerados pela placa AMD (só
  com geração FSR), medir fases 1 em 4 e proteger memória
  de vídeo.
- **Decisão de imagem visível, desligada**: limpeza de
  reflexo parcial e grupos de qualidade (sombras altas,
  raio de luz alto, reflexo e luz altos). Ligar custa placa;
  desligar volta ao padrão do jogo.
- **Aviso de divergência completo**: exposição, nitidez,
  detalhe de textura, multidão, trânsito e os grupos de
  qualidade também são nomeados quando o F10 diverge.
  Geração XeSS/desligada limpa o gerador residual do arquivo.
- **Tempo de placa por fase ganha** detile e entradas do
  XeSS como trechos próprios (só com o contador ligado).
- Nenhum ganho de FPS é declarado: o juiz é o teste
  dirigindo na mesma área densa, com o registro lido depois.

## V4.15 - aviso de divergência do F10 + correções da auditoria da área densa

- **Aviso quando o menu do jogo (F10) diverge do launcher**:
  se o F10 mudou o upscaler (ex.: Quality no launcher, Ultra
  Quality no jogo - um terço a mais de pixels), o vsync ou a
  geração de quadros, a página de Qualidade mostra os dois
  valores. Nada é sobrescrito: ajuste o launcher se a
  mudança foi de propósito, ou volte atrás no F10.
- **Prioridade alta, não máxima, nas fases pesadas** (mesmo
  interruptor): um degrau abaixo do máximo, para não travar
  quem segura a fila de descritores nem passar na frente de
  som e comandos. O ajuste manual continua podendo pedir o
  máximo.
- **A ordem das fases agora se conta no registro**: lotes,
  fases colocadas no começo do lote, fases movidas na
  retirada, lotes grandes demais para reordenar e lotes sem
  espaço - a cada dez segundos. Lote que não vai reordenar
  não segura mais a acordada das threads até o fim; a ordem
  em que pegam as fases não muda. A reordenação também não
  aloca mais memória segurando a trava da fila.
- **Medir retorno da placa amostrado** (mesmo interruptor,
  só contador): classifica 1 de cada 16 retornos em vez de
  todos, e o registro declara a amostragem. Na área densa
  ele custava em média 0,5 ms por quadro (pico de 6,4 ms)
  só para anotar; os números agora são os dos retornos
  amostrados, sem extrapolar.
- **Contadores de diagnóstico ganham o preparo por etapa**:
  com eles ligados, o registro traz o tempo de cada etapa
  do preparo (pergunta de escrita, envio pequeno/heap,
  sombra, antes da placa...) com média, máximo e histograma
  a cada mil envios. Só contador; desligado, nada muda.
- Nenhum ganho de FPS é declarado: a área densa a 20 FPS da
  auditoria era Ultra Quality ligado no F10 sobre placa já
  cheia, mais diagnóstico ligado para jogar. O juiz é o
  teste dirigindo na mesma área, com o registro lido depois.

## V4.14 - fases pesadas primeiro + c?lulas do 1.9.6/1.9.7

- **Fases pesadas primeiro** (pe?a do Clancy 1.9.6, ligada
  por padr?o l? e aqui, com interruptor para desligar): as
  threads que preparam a imagem pegam as fases mais pesadas
  antes das leves, para a fase longa n?o segurar o quadro
  inteiro. As listas s?o enviadas na ordem do jogo: a
  imagem n?o muda. No teste deles, em processador de seis
  n?cleos, +13-20% de FPS quando o limite ? o processador;
  aqui nenhum ganho ? declarado sem o teste dirigindo.
- **Prioridade m?xima nas fases pesadas** (desligada por
  padr?o no c?digo, ativada na instala??o do Diego para
  testar, com interruptor): as duas fases mais pesadas
  passam na frente de tudo enquanto rodam. Pode afetar som
  e comandos em processador de poucos n?cleos.
- **Farol sem o brilho quebrado na AMD** (ligado por
  padr?o, com interruptor): tira o brilho tipo TV fora do
  ar da lente do farol; a lente continua desenhada.
- **Mais mem?ria para textura em placa de 16 GB**
  (desligado por padr?o no c?digo, ativado na instala??o
  do Diego para testar, com interruptor): o or?amento de
  textura sobe do valor do Series X para at? 12 GB dentro
  dos limites da placa, contra a massinha. Usa mais
  mem?ria de v?deo; o log diz se subiu ou n?o.
- **Som mais leve para o processador** (desligado por
  padr?o no c?digo, ativado na instala??o do Diego para
  testar, com interruptor): decodifica??o do som com
  AVX2, mesmos samples.
- Corre??es sem interruptor, do 1.9.6: mem?ria recusada
  pelo limite do Windows ? pedida de novo por alguns
  segundos antes de falhar; upload que desiste acorda quem
  espera; c?pia de volta segura a fonte; leitura de
  textura que entra em p?nico n?o trava a fila.
- **Medir retorno da placa** (contador sombra, s? log,
  desligado por padr?o no c?digo, ativado na instala??o
  do Diego com interruptor): anota quantos dados voltam
  da placa para o processador, quanto disso n?o mudou
  (em peda?os de 256 bytes) e quanto custa conferir de
  quem ? cada peda?o. N?o pula, n?o reaproveita e n?o
  muda nada no jogo; serve para decidir, com n?mero
  nosso, se vale trazer a ideia de enviar s? o que
  mudou. Nenhum ganho ? declarado.
- Fora desta vers?o, com motivo: resid?ncia em segundo
  plano e guarda de or?amento do 1.9.6 conflitam com o
  nosso c?digo de resid?ncia j? modificado e ficam para
  redesenho medido; lote de barreiras, reaproveitar laje,
  heaps pequenos e log ass?ncrono seguem fora (risco na
  AMD ou placa pequena); passes de shader de limpeza s?
  um a um com prova visual, li??o do F16. Nenhum ganho de
  FPS ou textura ? declarado sem medi??o dirigindo.

## V4.13 - células exatas + contadores sombra + textos simples

- Avançado > Ajustes de teste ganha seis células exatas
  (desligadas por padrão no código, **ativadas na instalação
  do Diego para testar, com interruptor para desligar**;
  mesmo resultado, mesmos bytes, um fator por célula):
  **copiar só o que mudou** e **conferência uma vez só** no
  preparo rápido (a prova continua em toda passagem, nada
  amostrado), **ajudantes sem fila extra**, **conferir peças
  da placa em grupo** e **buscar com uma espera só** (HLSL,
  gate byte a byte na RX 9070) e **enviar cópias sem repetir
  o ajuste**.
- Contadores sombra novos, só log: histograma/máximo/
  população do split de submissão, contadores do kernel C++
  na linha de comparação, split do resolve no probe e
  grupos de busca na linha de passes da placa.
- **Leitura em grupo dos efeitos** e **só contar repetição**
  entram **desligados**: retraduzem na primeira abertura e
  não empilham com o bracket F16/tempos de placa em curso.
  Ligados, compõem o bit na máscara que o preset já escolheu
  em vez de serem anulados por ela.
- Aviso visível no Gráfico quando o redutor de ruído de
  reflexos/luz indireta está desligado sem substituto:
  nada é restaurado em silêncio, restaurar é decisão com
  custo. Nenhum comportamento gráfico muda.
- Todas as descrições do Avançado ficam curtas e simples,
  sem nome de variável interna; os avisos de valor manual
  mostram o nome simples do ajuste. Só texto.
- Correção da V4.12 (julgada downgrade no olho): texto da
  célula F16 corrigido (muda o arredondamento, não é exata)
  e, por decisão do Diego, F16 e tempos de placa ficam
  **desligados no combo dele** (diagnóstico/retradução só em
  sessão de medição). Retraduzir com Preparar shaders para
  sair do cache F16 antes de julgar o gráfico.
- Suspeitos do crash de loading (grupo/async/dynamic)
  seguem desligados. Nenhum ganho declarado sem o Diego
  dirigir a mesma rota, sem frame generation, e o log ser
  lido.

## V4.12 - CPUxGPU: tempos GPU por fase + F16 exato + detile LDS + hold sem clone

- Avançado > Células A/B ganha quatro células (desligadas por
  padrão no código, **ativadas na instalação do Diego para
  testar, com interruptor para desligar**): **Tempo de GPU por
  fase de render** (`CLANCY_CARD_TIMES`, diagnóstico: onde vão
  os ms de GPU do frame; perturba a medição, julgar nos dois
  lados do A/B), **F16 exato** (`CLANCY_F16_NATIVE`, mesmos bits,
  menos instruções; primeira abertura retraduz shaders),
  **Detile job-list via memória compartilhada**
  (`CLANCY_DETILE_JOBLIST_LDS`, registro lido uma vez por
  workgroup, mesmos bytes, gate byte a byte) e **Hold do heap
  sem clone duplo** (`CLANCY_HEAP_HOLD_MOVE`, precisa do K1).
  Contadores de diagnóstico ganham a linha de passes hash/
  compare sobre cópias (só log). Suspeitos do crash de loading
  (grupo/async/dynamic) seguem desligados. Nenhum ganho
  declarado sem o Diego dirigir e o log ser lido.

## V4.11 - roadmap: detile piso 2 + K2 sombra + warm compute + TAA nativo

- Avançado > Células A/B ganha três células (desligadas por
  padrão no código, **ativadas na instalação do Diego para
  testar, com interruptor para desligar**): **Detile job-list
  segmentos pequenos** (`CLANCY_DETILE_JOBLIST_SMALL`, piso de
  4 para 2 peças; 44% dos segmentos caíam em too_small),
  **Heap K2 sombra + probe** (só contadores, nada pulado;
  decide o próximo passo do heap) e **Warm compute pipelines**
  (`CLANCY_PIPELINE_PREBIND=compute`, peça do Jaxe
  reimplementada, com contador no log). Contadores de
  diagnóstico ganham detile/vodka/indirect (só log) e a
  staged-null ganha idade de repetição por slot.
- Picker de upscaler ganha **TAA do próprio jogo em escala
  nativa** (render cheio, custa FPS/VRAM): opção de imagem
  disponível, não ligada por padrão. Ray-query committed
  forçado, texture override e reflexo full além do título
  ficaram fora com motivo (já temos onde é correto / feature
  inexistente / sem ponto de apoio). Suspeitos do crash de
  loading (grupo, async, dynamic chunk) seguem desligados.
- Nenhum ganho declarado sem o teste do Diego dirigindo e o
  log lido depois.

## V4.10 - heap K1: emissão do kernel C++ + contador de divergência

- Avançado > Células A/B ganha **Kernel heap C++ emissão
  (K1)** (`CLANCY_HEAP_KERNEL_EMIT`, precisa da sombra K0;
  desligado por padrão no código, **ativado na instalação do
  Diego para testar, com o interruptor para desligar**):
  candidatos pelo índice C++ sem varrer o `by_watch`, refresh
  pelos spans em lote, cópias owned sob um lock só - o passe
  de heap de 7,36 ms de mediana do log de 17/12. Todo passe
  ainda compara spans com o Rust antes de usar; divergência
  volta ao Rust no mesmo passe e desliga o kernel.
- Contador de divergência no log a cada 1.000 passes
  (candidate compares, span compares, emit passes,
  divergences, disabled): divergência 0 com compares subindo
  é a prova do gate, não silêncio.
- Textos pt/en, demais idiomas em inglês; extra com a
  última palavra, nenhum preset liga. Nenhum ganho declarado
  sem o teste do Diego dirigindo e o log lido depois.

## V4.09 - descritores/CopyBatch/C++: toggles + contadores sombra (opt-in OFF)

- Avançado > Células A/B ganha: dynamic chunk 1024
  (`CLANCY_DYNAMIC_CHUNK=1024`, menos lock do heap de
  descritores, restos retêm slots - custo dito), async
  compute (`CLANCY_ASYNC_COMPUTE`, fila compute de verdade,
  pode regredir com GPU cheia) e três contadores sombra só de
  contagem, sem comportamento: `CLANCY_REMAKE_STATS`
  (remakes unchanged/away/null + tempo, sem skip),
  `CLANCY_COPY_FLUSH_STATS` (sends/runs/submissões da fila de
  cópia, sem single-flush e sem barreira enhanced em AMD) e
  `CLANCY_ROOT_STATS` (DWORDs de root signature e
  promovidos/recusados, sem promote/reordem). Detile
  job-list/grupo e kernel K0 já eram toggles (V4.06); K1/K2
  NÃO entraram sem gate do K0 na rota. Textos pt/en, demais
  idiomas em inglês; desligado nada chega ao ambiente, extra
  com a última palavra, nenhum preset liga.
- Nenhum ganho declarado sem A/B do Diego, mesma rota, sem
  frame generation, um fator por vez.

## V4.08 - células Ryzen/paging/bindless (opt-in OFF)

- Avançado > Células A/B ganha dez células novas, todas
  desligadas por padrão e com custo visível (pt/en; demais
  idiomas em inglês): thin 6 para 5/4 (`CLANCY_THIN_THREADS`),
  prioridade thin sob demanda (`CLANCY_THIN_PRIORITY=demand`),
  DirectStorage 6 para 4/3 e early makers 4 para 2/3 (vencem o
  valor do preset, dito na página; valor manual diferente no
  `extra` continua vencendo), reserve1 (`CLANCY_CORES`),
  pipeline in-world 3 para 1, recording 5 para 6 com o custo
  declarado de desligar o async compute do título, paging
  heartbeat só contador (`CLANCY_PAGING_HEARTBEAT`: as duas
  esperas sem teto acordam a cada 50 ms e contam a espera;
  nada é liberado), trim kept fora do lock MIPS com teto de
  512 entradas/512 MiB por look (`CLANCY_KEPT_TRIM_OUTSIDE`) e
  hosted retry no launcher (`CLANCY_HOSTED_RETRY`, motor já
  existia). Governador enforce e correção de staged nula NÃO
  entraram: só com contador condenando; o contador de staged
  nula por motivo entra no censo de descritores.
- Nenhum ganho declarado sem A/B do Diego, mesma rota, sem
  frame generation, um fator por vez.

## V4.07 - contadores de diagnóstico completos (opt-in OFF)

- O interruptor "Contadores de diagnóstico" (V4.06) agora liga
  também `CLANCY_DS_STATS` (fila/inflight/histograma/esperas/
  fallbacks do DirectStorage) e `CLANCY_TEX_AGE` (idade de
  textura e deferred-visible, o juiz do A/B de drain), que
  tinham ficado fora. Somam-se duas flags novas só de log,
  desligadas por padrão e ligadas pelo mesmo interruptor:
  `CLANCY_DXGI_BUDGET_LOG` (a linha de budget/uso/reserva do
  DXGI que já era consultada, promovida de debug para info na
  mesma cadência, sem poll nem shed novo) e `CLANCY_FLAG_DUMP`
  (dump único alfabético das flags efetivas/ausentes na
  abertura, para o diff entre as pernas do A/B ser só a
  célula). Custo visível na nota do interruptor nos 11
  idiomas: volume de log e CPU pequena, igual nos dois lados.
  Desligado, nenhuma flag chega ao ambiente; o `extra` continua
  com a última palavra e nenhum preset mexe no interruptor.
- Nenhum ganho de FPS ou textura é declarado: é a baseline de
  contadores para o A/B do Diego, mesma rota, sem frame
  generation, um fator por vez.

## V4.06 - c?lulas A/B no launcher (opt-in OFF) + contador DirectSlab honesto

- Avan?ado ganha a se??o "C?lulas A/B (opt-in, desligadas por
  padr?o)" com cinco interruptores, custo vis?vel em cada nota e
  nenhum ligado por padr?o: textura vis?vel n?o espera a fila
  (`CLANCY_DRAIN_VISIBLE_EXTRA_MB=12`, a corre??o da V4.04 que
  estava parada por falta de interruptor), contadores de
  diagn?stico (`CLANCY_MIP_GAP` + `CLANCY_DESCRIPTOR_CENSUS` +
  `CLANCY_DRAIN_STATS`, s? contadores), detile job list
  (`CLANCY_DETILE_JOBLIST`) e o agrupamento entre trocas de
  arena (`CLANCY_DETILE_JOBLIST_GROUP`, desabilitado at? o job
  list ligar, para n?o ser bot?o morto), e o kernel heap C++
  sombra K0 (`CLANCY_HEAP_KERNEL`, s? compara; emiss?o continua
  Rust). Desligado, nenhuma flag chega ao ambiente; o `extra`
  continua com a ?ltima palavra e a diverg?ncia ? listada na
  p?gina. Nenhum preset de motor ou imagem mexe nesses
  interruptores/flags, ent?o aplicar preset n?o reaplica sobre
  a escolha feita aqui; os interruptores viajam em perfil de
  configura??o e persistem no `launcher.ini` como as outras
  escolhas. Textos em portugu?s e ingl?s (os outros idiomas
  caem para o ingl?s, como no padr?o do projeto).
- Contador do DirectSlab consertado: o desperd?cio era sempre
  zero porque o chamador passava o tamanho j? arredondado como
  pedido e alocado. Agora o waste real (classe alocada menos o
  pedido) ? contado, junto com chunk rolls e chunks novos do
  scratch, s? com a c?lula ligada e sem mudar comportamento.
  Teste unit?rio trava o waste.
- Nenhum ganho de FPS ou textura ? declarado: cada c?lula se
  julga em A/B do Diego, mesma rota, sem frame generation, um
  fator por vez (contadores ligados nos dois lados).

## V4.05 - launcher reformulado: hero grande, Quality em uma linha, sem doca no Inicio

- Janela padrao maior (1280x800, minimo 760x540 responsivo) e barra
  superior unica: marca, areas como pills de navegacao (ativa em
  gradiente laranja-rosa) e Atualizacoes/idioma.
- Inicio sem a doca/resumo quadrado e sem JOGAR duplicado: hero
  full-width grande com arte procedural nossa em camadas (ceu
  violeta/rosa, sol grande, skyline distante com nevoa, skyline
  perto com janelas acesas e telhados variados, agua com reflexo),
  titulo em duas linhas, um unico JOGAR em gradiente laranja-rosa,
  estado de prontidao e salvo automatico no veu, fechar-ao-abrir e
  LivePix discretos nas bordas. A doca com resumo e JOGAR continua
  nas outras areas.
- Quality: os 5 presets de imagem em cards iguais, uma linha so,
  visiveis sem rolagem no tamanho padrao -- Performance,
  Equilibrado (Series S), Detalhe (Series X), PS5 Pro (AMD) e
  Maximo (Cinematic) -- com render interno, custo de GPU e selo
  ATIVO derivado (borda ciano, brilho rosa). Textura sempre cheia;
  frame generation, resolucao de saida, extra e pastas intocados;
  aplicar mostra o diff, salva backup e tem Desfazer. O PS5 Pro
  (AMD) segue celula de diagnostico honesta: FSR Balanced
  ~1485x835 em 1440p, sem Ray Reconstruction, sem promessa de
  equivalencia, nunca padrao nem sugestao, so onde FSR e o caminho.
- Prontidao em faixa de 5 celulas iguais abaixo dos cards; busca
  compacta no cabecalho da secao Quality.
- Animacao com funcao: entrada escalonada (hero, cards, faixa),
  hover/press nos cards e botoes, pill de aba e crossfade na troca
  de area, parallax leve das camadas do hero e vida sutil na arte
  (estrelas, reflexo), tudo desligado com reduced motion do
  Windows e sem repaint continuo fora do Inicio focado.
- Persistencia mantida (launcher.ini fonte da verdade, sem sync do
  F10 na abertura); F9 e F10 nossos intocados (gate de diff so
  launcher/textos/changelog). Sem ganho de fps declarado: e
  launcher.

## V4.04 - launcher hero + presets de imagem; textura visivel nao espera o teto do drain (opt-in)

- Inicio vira tela de largada de verdade, no padrao visual do
  larp-more-better universal mas com arte e identidade nossas:
  hero procedural de por-do-sol (cidade, ponte, sol listrado) na
  paleta grafite/rosa/laranja/azul, titulo BIGBIG grande, JOGAR
  dominante no hero (a doca mantem o dela em toda area), estado
  "Salvo automaticamente" visivel, chips de prontidao e busca
  logo abaixo. Sem asset de imagem, sem arte emprestada.
- Cards de preset de imagem comparaveis no Inicio: Performance
  (FSR Performance ~50%/eixo), Equilibrado (FSR Quality ~67%),
  PS5 Pro (AMD) (FSR Balanced ~58%, ~1485x835 em 1440p), Detalhe
  (FSR Native 100%) e Maximo (Native + AF 16x + textura distante
  AMD). Textura sempre cheia; frame generation, resolucao de
  saida, extra e pastas intocados. Aplicar mostra o diff antes,
  salva backup e tem Desfazer; selo ATIVO derivado dos valores
  atuais. O PS5 Pro (AMD) e celula de diagnostico de pixels, sem
  Ray Reconstruction e sem promessa de equivalencia, nunca
  padrao nem sugestao, e so aparece onde FSR e o caminho.
- Persistencia da V4.03 mantida (launcher.ini fonte da verdade,
  sem sync do F10 na abertura); F9 e F10 nossos intocados.

- Relato urgente de massinha com delay grande; log da sessao de
  16/12/2026 (10 min dirigindo, V4.03) medido: upload depois de
  aceito pousa em no maximo 1 frame e o flip media 0,42 frame, mas
  o teto de drain de 12 MiB adiou 13.358 eventos de grupo antes do
  upload, 1.097 deles visiveis na tela. A espera e na fila antes da
  copia, nao na copia. Kept mips saturado no teto de 2048 MiB
  (1990-2047) e VRAM 11,6/13,7 GB do orcamento registrados; censo
  de descritores e mip desejado-vs-mostrado estavam desligados,
  sem dado nesta sessao.
- Novo opt-in `CLANCY_DRAIN_VISIBLE_EXTRA_MB=<MiB>` (desligado por
  padrao, clamp 64 MiB, runtime-only): grupo de mip visivel pode
  passar do teto do drain gastando uma allowance extra por drain;
  grupo invisivel continua preso ao teto, e desligado a selecao e
  identica a anterior (teste trava). Sugerido para A/B: 12.
  Nenhum ganho declarado sem A/B na mesma rota sem Frame
  Generation, lendo o deferred-visible da linha TEX_AGE e o 1% low.
- F9 e F10 nossos intocados; launcher.ini preservado no deploy
  (upscaler FSR Quality e escolha do jogador).

## V4.03 - launcher tunado: cards de preset e chips de prontidao

- Inicio vira tela de largada: os presets de motor existentes
  (Padrao/Streaming/Turbo experimental) como cards comparaveis na
  paleta do BIGBIG (grafite/rosa/laranja/azul), selo ATIVO no
  preset ativo, selo personalizado quando a configuracao foi
  mexida fora do preset, sugestao para esta maquina por VRAM
  (16 GB: Streaming; nunca o experimental, nunca config degradada
  de textura/upscaler). Aplicar usa o mesmo dialogo de diff e o
  mesmo Desfazer de Suporte/Apoio; nada e aplicado so por abrir a
  tela, nenhum numero de FPS no card.
- Chips de prontidao no Inicio, so com estado real: pasta do jogo,
  perfil/extra sobrescrevendo, atualizacao conhecida, shaders
  (primeira abertura compila) e jogo ja aberto. So bloqueia o que
  ja bloqueava (sem pasta do jogo, jogo aberto); atencao nunca
  trava o JOGAR.
- Persistencia corrigida (relato urgente: configuracoes nao
  salvavam e precisavam ser refeitas a cada abertura): o
  launcher.ini e a fonte da verdade na abertura -- o sync do F10
  nao sobrescreve mais as escolhas salvas com o que o jogo gravou
  nas settings dele; picker/slider preservam valor salvo que nao
  oferecem em vez de resetar para a primeira opcao ao visitar a
  pagina; save que falha continua pendente e tenta de novo (antes
  era dado como salvo e a escolha se perdia em silencio), com
  fsync antes do rename atomico.
- Grafico abre com o resumo do preset/personalizado, mesma fonte
  de verdade do Inicio. Sem F10 novo (o nosso fica), F9 intocado
  com gate de diff, LivePix fora do caminho da largada. Captura
  real para julgamento do Diego fica pendente da abertura que ele
  autorizar; nenhum ganho de FPS declarado.

## V4.02 - opcoes de imagem no launcher + RT hold 1.9.5 opt-in OFF

- Interruptores novos na pagina Qualidade/Grafico, desligados por
  padrao, custo visivel no texto: filtro anisotropico 16x
  (`anisotropy_16x` -> `CLANCY_ANISOTROPY=16`, motor ja existia;
  ~3-5% de FPS em 1440p na RX 7800 XT do Clancy oficial, local nao
  quantificavel sem A/B) e texturas distantes mais nitidas AMD
  11 GB+ (`amd_texture_distance` -> `CLANCY_AMD_TEXTURE_DISTANCE=1`;
  distancia 1,5 so em runtime, valor escolhido diferente de 1,0
  mantido, nada gravado nas settings; os dois juntos ~13% na
  referencia upstream). Onde o `extra` (preset) ja define a
  variavel, a pagina nomeia a divergencia em vez de o interruptor
  parecer a verdade. O interruptor AMD so aparece onde serve
  (AMD 11 GB+ ou placa desconhecida).
- RT hold na forma do Clancy 1.9.5, nunca a do 1.9.4:
  `CLANCY_RT_HOLD_FRAMES=60` segura os dispatches RT nos primeiros
  60 quadros que tracam, uma vez por partida; pausa/mapa/loading
  nao redisparam (teste trava isso). Opt-in OFF, runtime-only.
  Gather barrier e FSR FG hold do 1.9.4 ficam fora desta versao,
  declarados; traducao de shader nova/epoch tambem fora.
- Correcoes 1.9.4 conferidas seletivamente: retry de leitura com
  sharing violation e diagnostico de device-removed ja tinham
  equivalente local e nao foram duplicados. Nenhum ganho de FPS
  declarado sem A/B um fator por vez, mesma rota, sem FG.
  Credito: interruptores e RT hold do Clancy 1.9.4/1.9.5 (ka1qux),
  reimplementados; ver NOTICE.

## V4.01 - restante Bogdy/LARP opt-in OFF

- DirectSlab geometrico em scratch GPU_UPLOAD (`CLANCY_DIRECT_SLAB`), contador heap direto, sendprep seguro decisao/vetos (`CLANCY_SENDPREP_SPLIT`), prebind bind-only (`CLANCY_PIPELINE_PREBIND`), VRAM guard histerese 90/88/85 (`CLANCY_VRAM_GUARD`, shadow primeiro), contador compilacao shader, `CLANCY_CORES=reserve1/2/3`. Equivalentes ja existentes nao duplicados. Tudo OFF, nenhum ganho declarado sem A/B.

## V4.00 - grande virada: launcher que reflete o jogo + motor opt-in OFF (integracao impl322, renomeada de V3.22 pelo Diego)

- Integracao das frentes A-E: diagnostico V3.21 do GPT, launcher
  (frente B), motor (frente C), config/perfil restaurado da base
  boa (frente D) e auditoria (frente E). Tudo que e peca nova de
  desempenho nasce opt-in OFF e runtime-only; nenhum default de
  motor muda. Nenhum ganho de FPS/textura declarado: NAO
  QUANTIFICAVEL SEM BENCHMARK (A/B um fator por vez, mesma rota,
  sem Frame Generation, abertura pedida pelo Diego). F10 fica
  para depois da V4.01.
- Detile: pool scratch envenenado por panic agora e descartado
  inteiro E o poison e limpo (`clear_poison`), com teste de
  panic injetado provando descarte, poison limpo e retencao
  depois da recuperacao (antes o pool novo era descartado de
  novo a cada lock). `Prepared` documenta o invariante de
  lifetime via `gpu_holds`, sem fence wait no Drop.
- Perfil V400 capturado da base boa V319 (textura full, FSR
  native, vsync off, FG da base boa), nao da config degradada
  (FSR Quality/FG FSR/vsync on) que estava instalada.

- Auditoria Bogdy/LARP conferida peca a peca: heapfeed mapped-direct
  (GPU_UPLOAD), governor/zona de pressao, submit coalesce/ahead,
  mesh warm, censo de descritores, threads thin/subrender/DS/early e
  wave32/shader-opt/fast-fp ja tinham equivalente e nao foram
  duplicados. O que nao tinha prova entrou como contador OFF
  `CLANCY_BOGDY_AUDIT_STATS=1` (place-slab geometrico, candidatos
  sendprep, candidatos prebind fora do mesh, VRAM guard AMD a 88%):
  nada e slabado, dividido, prebindado ou trimado diferente.

### Launcher que reflete o jogo (frente B)

- Catalogo de versoes publicadas com SHA-256 do zip visivel antes do
  clique; instalar continua sendo clique apos pergunta, nunca
  silencioso, e verificar ao abrir pode ser desligado
  (`check_updates`).
- Rollback em 1 clique para a versao anterior: binarios + perfil
  guardados juntos em `backups\previous-version` com manifesto de
  hashes conferido antes de restaurar; a versao deixada fica guardada
  (rollback reversivel). Cache e saves intocados.
- Relatorio redigido com previa: o pre-voo mostra o texto redigido
  (usuario, nome do PC e qualquer `Users\<nome>` fora) antes de
  gravar; o relato de crash passa pela mesma redacao.
- Minidump de crash opt-in (`crash_minidump`, desligado por padrao):
  Windows Error Reporting por usuario grava dump pequeno em
  `logs\dumps`, ultimos 5, nada enviado.
- Memoria informacional na pagina Qualidade: economia de 8 GB visivel
  onde vale, desligada e dita na placa de 16 GB, sem preset economia.
- Launcher refletindo: chip de perfil limpa ao editar opcao do perfil;
  `extra` vencendo a tela aparece como diff; `CLANCY_POOL_NATIVE`
  inerte (budget padrao, placa >=10 GB) avisa; `fg_backend=streamline`
  onde nao roda avisa e o `menu_style.ini` velho e forcado de volta
  para `ngx`. Teste da cadeia opcao -> perfil -> env.
- Ideias do launcher Victory Bogdy reimplementadas em codigo proprio,
  credito no NOTICE. Sem ganho de FPS declarado; F10 fica para depois da V4.01.

### Motor: 8 GB, descritores e contadores (frente C; opt-in OFF)

- Integradas seletivo as branches vodkafps-a (contadores
  espera/miss/bind/owned), vodkafps-b (yield/warm/sparse) e
  vodkafps-c (upload/prefetch), todas OFF e runtime-only.
- CLANCY_VRAM_SAVING=1 (OFF): forma 8 GB so sob pressao - placa
  com budget ate 10 GiB e uso >= CLANCY_VRAM_SAVING_TARGET_PCT
  (88) do budget: teto de kept mips cai para 1024 MiB e peca de
  heap de buffer vira best-fit de verdade. Placa maior (16 GB
  incluida) ou sem pressao: inativo, logado por motivo, nada muda.
- CLANCY_PIPELINE_DEFER=1 (OFF): primeiro ask de pipeline nao
  feita, nao-lasting, nao-cull, nao-quad adia em vez de esperar
  (draw cai naquele frame); o proximo ask espera inteiro.
- CLANCY_HEAP_TRIM_EMPTY=1 (OFF): sob pressao de VRAM, spare de
  heap de placa vazio sai no sweep de 1 s sem esperar 5 s idle.
- Contadores OFF: CLANCY_QUAD_MASK_STATS (variantes
  pedidas/feitas/mantidas/puladas), CLANCY_INDIRECT_STATS
  (ExecuteIndirect por motivo, stride 12 separado) e
  CLANCY_DESCRIPTOR_CENSUS (donos do anel dinamico, unknown=0).
- Detile job-list GROUP conferido: ja existe OFF
  (CLANCY_DETILE_JOBLIST_GROUP, inerte sem CLANCY_DETILE_JOBLIST).
- Nenhum default muda, nenhum ganho declarado: NAO QUANTIFICAVEL
  SEM BENCHMARK. A/B um fator por vez, mesma rota, sem Frame
  Generation, abertura pedida pelo Diego.

### Vodkafps-b (pecas restantes Vodka 0.7.6/RDNA pre.4; opt-in OFF)

- CLANCY_THIN_STREAM_YIELD=1: tradutor em lista de fundo que ninguem
  espera cede o nucleo a cada 4 chunks (nunca com submissao drenando,
  lista requerida, waiter ou inline); yields contados na linha do
  CLANCY_THIN_WAIT_STATS.
- CLANCY_DS_YIELD=1: worker de I/O do DirectStorage cede o nucleo a
  cada 4 jobs terminados, antes da proxima leitura; landing nao cede
  (publica a conclusao da textura).
- Heap-pass paralelo (pre.4) NAO portado: picks mutavel sob um lock so,
  acoplado a kernel/device-removed/spans; no lugar,
  CLANCY_HEAP_BURST_STATS=1 conta slots/pass em buckets 64/1024/8192
  com ms medio, linha a cada 256 passes, para julgar se burst paga o
  redesenho.
- CLANCY_WARM_VRAM_CAP=1: cap de pipelines drawn residentes escalado
  por VRAM (1/32 da placa a ~70 KiB/pipeline, clamp 1500..12000;
  16 GiB = 7489) em vez do fixo 6000; CLANCY_DRAWN_CAP explicito e o
  lift uncapped continuam vencendo.
- CLANCY_SPARSE_CHECK=1: diagnostico que valida cada batch de
  UpdateTileMappings e invariantes do registro sparse, conta e avisa
  sem alterar nenhum mapeamento.
- Tudo opt-in OFF e runtime-only; nenhum default muda, nenhum ganho
  de fps declarado: NAO QUANTIFICAVEL SEM BENCHMARK. A/B um fator por
  vez, mesma rota, sem Frame Generation, abertura pedida pelo Diego.
### Vodkafps-c (upload fila/latencia + prefetch por velocidade; opt-in OFF)

- CLANCY_UPLOAD_LATENCY_STATS=1 (OFF, runtime-only): contadores da
  fila de copia de textura - latencia da fence dos drains roteados
  (limite superior, poll por drain), elegiveis que o gate de bytes
  ou a particao deixam na fila grafica, backlog e distribuicao de
  velocidade da camera, linha a cada 5 s. Nao muda comportamento.
- CLANCY_MIPS_SPEED_PREFETCH=1 (OFF, runtime-only): com a camera
  rapida (EMA + histerese), gate da fila de copia cai para 256 KiB
  e budget de drain definido dobra. Nao e prefetch espacial: op de
  mip na fila nao tem posicao no mundo para escolher textura.
- Nenhum default muda, nenhum ganho declarado: A/B um fator por
  vez, mesma rota, sem Frame Generation.

## V3.21 - diagnostico de esgotamento de descritores (GPT)

- Log de recusa de alocacao de descritor dinamico agora nomeia
  o call site exato que pediu os slots (`caller=` nos logs de
  recusa do circuit breaker e de sem-run-livre; o log de
  reclaim-and-retry nao ganhou o campo).
- Contadores de ingress de textura (`title texture ingress
  create/map/unmap/write/evented/video/feed`, a cada 1.000
  submissions, atras de `CLANCY_TEX_AGE`): so contagem, nenhum
  comportamento muda.
- Marco diagnostico apenas: nao corrige a saturacao do anel de
  descritores, qualidade/streaming de textura nem FPS nativo.
  Delta de `failures` dirigindo segue nao medido ate a sessao
  pedida pelo Diego.

## V3.20 - fpsports (heap K2 shadow + detile joblist group; opt-in OFF)

- Rust: CLANCY_HEAP_K2_SHADOW=1 (OFF, runtime-only) classifica cada
  refresh do heap_buffers (owned/plain/exact/dirty/clean) sem pular
  nada: mesmo conjunto, mesma ordem, mesmos holds. Oraculo de
  falso-skip (clean com bytes copiados = prova falhou, contado
  inteiro) e custo economizavel medido (clean_update_us - decide_us)
  por origem, log a cada 256 passes. Decide se o K2 merece existir
  antes de qualquer skip; gate: false_skip=0 e >=0,5 ms mediana ou
  >=2 ms P95 por frame na rota.
- HLSL detile job-list: CLANCY_DETILE_JOBLIST_GROUP=1 (OFF,
  runtime-only, inerte sem CLANCY_DETILE_JOBLIST) agrupa segmentos
  nao-consecutivos da mesma arena (A-B-A vira um dispatch/tabela),
  com fallback em dois niveis nunca pior que o caminho segmentado e
  contadores de grupo (tentativas, fundidos, pecas capturadas,
  fallback por motivo). Kernel HLSL inalterado; so o host monta a
  tabela.
- Pesquisa fpsports (sem codigo): outros ports/emuladores convergem
  em nao bloquear o frame, cache perfilado pelo uso, nao sincronizar
  CPU-GPU sem necessidade, coerencia por evento e menos trabalho por
  draw; RE somente leitura da copia Xbox confirma DirectStorage como
  caminho de streaming, memoria paginada/scatter, textura swizzled
  Scarlett e BVH pre-construido em lote. Original do GTA intocada.
- Nenhum default muda, nenhum ganho de fps declarado: impacto NAO
  QUANTIFICAVEL SEM BENCHMARK. A/B um fator por vez, mesma rota, sem
  Frame Generation, abertura pedida pelo Diego.

## V3.19 - C++/HLSL/Rust cppnext (detile job-list gate + drain stats; opt-in OFF)

- HLSL detile job-list: fallback contado por motivo (segmento pequeno,
  sem passe, plano recusado, sem tabela), totais como denominador e log
  mesmo quando tudo cai no fallback. Gate em device real na RX 9070:
  harness job-list e base byte a byte verdes com TILE8 desligado e
  ligado, em processos separados, jogo fechado. Flag continua OFF;
  A/B um fator por vez, mesma rota, sem Frame Generation.
- Rust: CLANCY_DRAIN_STATS=1 (OFF, runtime-only) com EMA, nivel do cap,
  transicoes/dwell, bytes, deferidos cap x budget e tempo de selecao,
  para julgar a histerese do drain com contador.
- Kernel C++ heap K2 na forma original nao entrou: o probe mostrou
  copias owned sem journal para pular por versao; proxima peca segura e
  shadow medindo custo economizavel sem pular nada.
- Nenhum default muda, nenhum ganho de fps declarado: impacto NAO
  QUANTIFICAVEL SEM BENCHMARK.

## V3.18 - rodada de limpeza clean317 (robustez + codigo morto + docs; sem ganho declarado)

Auditorias read-only A (textura), B (codigo/flags) e C (robustez) da
V3.17, so o escopo seguro: nenhum default de gameplay muda sem prova,
nenhum ganho de fps/textura declarado (impacto = NAO QUANTIFICAVEL
SEM BENCHMARK A/B um fator por vez, mesma rota, sem Frame Generation,
abertura pedida pelo Diego). O dirty de outra frente em
`detile_gpu.rs` (A1/A9) nao foi tocado.

- **C1 limpar cache com guarda**: `clear_cache` canonicaliza e recusa
  raiz, pasta `data`, pasta do jogo/instalacao, ancestral delas e
  link; link dentro do cache sai como link, sem seguir o alvo. O
  dialogo mostra o caminho exato antes de apagar. Teste com junction.
- **C3 perfil**: aplicar perfil vazio/ilegivel/sem chave conhecida e
  recusado com erro nomeado, sem backup e sem resetar `extra` nem
  escolhas. Perfil de deploy so com `PROFILE_KEYS` (sem caminhos).
- **C2/C6 build/package fail-closed**: build e package recusam
  arvore dirty (override explicito `-AllowDirty`), build com
  `--locked`, `Test-Zip` recusa entrada duplicada/variante de caixa,
  versao validada (`V<major>.<minor>[.<patch>]`), `VERSION` com
  `--dirty` quando o override e usado. Selftests dos casos novos.
- **C7 escrita atomica**: ini do jogo (`set_ini_values`/`set_values`)
  via `write_atomically` (tmp com pid + rename); tmp com pid tambem
  em `Settings::save` e nos perfis.
- **C8 logs**: `play.log`/`play-out.log` rotacionam para
  `*.previous.log` antes de truncar (o log do crash anterior nao
  some se o spawn falhar); poda limitada e segura de metrics
  (20 mais novos) e logs (20), so arquivo regular direto em `logs`.
- **B limpeza provada**: fora `mfg_loaded` (morto), a linha de doc da
  flag fantasma `CLANCY_KEEP_DRAWN` (a real e
  `CLANCY_KEEP_DRAWN_PIPELINES`) e a citacao a `CLANCY_WHEEL_SENS` no
  comentario; 31 flags de `perf_flags.rs` documentadas em
  `docs/environment-variables.md`; `CopyQueuePhase` vira `cfg(test)`.
- **Parser bool unico**: dlssd, latewarp e playstation leem pelo
  `switch::flag`/`flag_in` preservando os defaults (subframe segue
  default on); typo agora avisa e le o default, nunca liga sozinho.
- **build.rs**: versao de exibicao compartilhada em
  `build_support/display_version.rs` (um fallback so, atualizado
  para V3.18; era V2.1 duplicado).
- **A2 barreira de copia**: `AccessAfter` cobre
  `COPY_DEST | COPY_SOURCE` (o run seguinte pode ler o que o
  anterior escreveu); fallback do cast para a lista com barreira
  agora e contado. Default AMD (barreira off) intacto.
- **A4/A3 cullfirst**: programa com cara de cull fora da cadeia loga
  uma vez por nome (buraco visivel); os dois culls que faltavam
  (agua/ray-binning) entram so com `CLANCY_CULL_FIRST_EXTRA=1`
  (opt-in OFF, runtime-only). A5 (teto da espera) e A6 (head do
  drain furando o tier) ficaram fora: mexem em comportamento de
  espera/drain e pedem desenho + A/B proprio, registrados aqui.

## V3.17 - instrumentacao gptuse F1-F5 + markers/dump sonda (tudo opt-in OFF, sem ganho declarado)

Tudo opt-in OFF e runtime-only no manifesto (toggle de A/B nao esfria o
manifesto quente), sem mudanca de default, shader, DXIL ou textura.
Nenhum ganho de fps declarado: impacto = NAO QUANTIFICAVEL SEM
BENCHMARK A/B um fator por vez, mesma rota, sem Frame Generation,
abertura pedida pelo Diego.

- **F1 hitch completo (`CLANCY_HITCH=1`, flag existente)**: chamadores
  que faltavam -- espera de pipeline dividida compilou-aqui x esperou
  worker, custo de textura/preparing, Present, draws derrubados;
  causa dominante pelo maior tempo numa thread (nao pela soma) e
  histograma de frames >=50 ms por causa (pipeline/textura/placa/
  nao-notado) na linha existente.
- **F2 mip gap (`CLANCY_MIP_GAP=1`, `CLANCY_MIP_GAP_TOP=<0..64>`)**:
  desejado x mostrado por texinfo como episodios com censura
  declarada (wanted_down/up, slot liberado, reuso), tempo-ate-afiar
  em buckets, deficit nivel-ms/placeholder, proxy de tamanho
  rotulado `proxy_*` (nunca carro/terreno/pessoa chutado) e top-N de
  conteudos p/ mapa manual por checkpoint.
- **F3 bytes em voo (`CLANCY_BYTES_FLIGHT=1`)**: foto por estagio
  (DS enfileirado/executando, landing, fila de mips, fila de
  texevents; store writer em coluna separada fora do total), cada
  byte num estagio so, estagio sem fonte = `n/a`, mais o pedaco do
  ultimo drain (grupos/bytes/maior grupo).
- **F4 serie V**: subconjunto visivel dos episodios pela juncao
  handle->conteudo no drain, e tempo da camada (grupo gravado)
  separado do tempo do titulo.
- **F5 chunk configuravel (`CLANCY_MIPS_BUDGET_CHUNK_GROUPS=<1..16>`,
  default 16 = comportamento anterior)**: fator de A/B do tamanho do
  pedaco; valor invalido avisa e mantem 16, efetivo logado.
- **Markers PIX proprios**: com forwarding ligado
  (`CLANCY_PIX_MARKERS=1`), `SetMarker` grossos da camada
  (`BIGBIG: mip drain`, `BIGBIG: texture drain`), sem marker por
  draw e sem shim WinPixEventRuntime; markers retail p/ RGP/RGD/
  .dxdmp seguem dependendo do modo de anotacao do driver.
- **Sonda DirectX Dump (`CLANCY_DUMP_PROBE=1`)**: na criacao do
  device, pergunta `D3D12_FEATURE_DUMP_FILE` e loga suporte do SO,
  tier e mascara de opcoes do driver. So sonda: nenhum overhead
  configurado, nada retido, nenhuma ferramenta instalada.

## V3.16 - Clancy 1.9.2+1.9.3 seletivo, Vodka 0.7.6/RDNA pre.3/.4 e larp-amd 4.7.4 (tudo opt-in, sem ganho declarado)

### Clancy 1.9.2 + 1.9.3 seletivo

Tudo opt-in OFF e runtime-only no manifesto, exceto: a barreira da fila
de copias desligada em AMD por padrao (estabilidade RX 9070, rollback
`CLANCY_COPY_ENHANCED_BARRIER=1`) e dois fixes sem flag da 1.9.3 (mutex
do allocator em runtime p/ runtime VC++ antigo; crash log em uma escrita
so). Nenhum ganho de fps declarado: promocao so por A/B um fator por vez,
mesma rota, sem Frame Generation.

- **Copy queue sem barreira global em AMD** (1.9.2 23052886f7):
  `CLANCY_COPY_ENHANCED_BARRIER` unset = off em AMD/on nos outros,
  `1` forca on, `0` off; contadores de barreiras/runs no log.
- **`CLANCY_TITLE_PRIORITY_CAP=1`** (1.9.2 a5988698e6): prioridades do
  titulo seguradas em above normal, time-critical passa. (Na 1.9.3 o
  upstream liga por padrao em CPU <=12 threads ou hibrida; aqui segue
  opt-in, e o PC de medicao tem 12 threads.)
- **`CLANCY_PAGER_YIELD=1`** (1.9.2 920c68effd): yield apos streak >16
  de recusas do pager, contador na linha de admissao.
- **`CLANCY_DRAWN_UNCAPPED_AUTO=1`** (1.9.2 e9ac983+6f42b2): levanta o
  teto de pipelines desenhados so com RAM >=23 GiB e placa >=11 GiB;
  `CLANCY_DRAWN_CAP` explicito vence nos dois sentidos.
- **`CLANCY_D16_BIAS=1`** (1.9.3 87084ed, upstream liga por padrao):
  bias constante de profundidade D16 x256 p/ host D24 (acne de sombra);
  blob com nome novo, chave da lista mantida. O bias secundario de
  sampler da mesma peca ja existia (`CLANCY_SECONDARY_BIAS`, ligado).
- **`CLANCY_CARD_WAIT_WATCHDOG=1`** (1.9.3 a317932+52d92aa, upstream
  incondicional): alimenta o watchdog do titulo de 5 s a 60 s numa
  espera longa pela placa.
- Fora desta rodada, com motivo no relatorio: retire hold (medido mais
  lento upstream, OFF, page fault de placa 8 GB; nosso retire difere),
  heap slot AMD e skinning fold (traducao de shader/epoch, retraducao
  em massa), FSR 3 p/ RX 5000/6000 (RX 9070 nao usa), perfil PS5 Pro e
  hints do launcher (launcher proprio).
- **`CLANCY_MESH_WARM=1` (opt-in, desligado; upstream 1.9.2 f3a455a053
  liga por padrao):** pipeline de malha criado em jogo por worker e
  mantido e gravado uma vez nesse worker, antes de publicar, numa lista
  propria fechada e nunca executada (heaps de 1 descriptor, root
  signature, PSO, `DispatchMesh` de 1 grupo), para o driver terminar a
  compilacao ali e nao no primeiro draw da thread do titulo (upstream
  viu frames de 0,8 s e 2,9 s). Vertex/pixel intocados, thread do titulo
  nunca envolvida, runtime-only no manifesto. Sem a flag, identico ao
  anterior. Nenhum ganho declarado sem A/B mesma rota sem FG.

- **`CLANCY_ASYNC_SAVES=1` (opt-in, desligado; upstream 1.9.2
  bc439701f8 liga por padrao):** updates de save escritos numa thread
  nossa, um por vez na ordem de submissao, mesmo staging/flush/rename;
  o resultado async so sai depois do commit, leitura/enumeracao/quota/
  delete esperam os updates anteriores e o processo espera no fim.
  Sem writer (ou sem a flag), submit sincrono como antes. Testes
  offline de ordem/integridade/falha. Runtime-only no manifesto.
  Nenhum ganho declarado sem A/B mesma rota sem FG.
- `CLANCY_INFLATE=libdeflate` (opt-in, padrao inalterado `zlib` streaming):
  inflate zlib whole-buffer via libdeflate nos workers do DirectStorage,
  adaptado do Clancy 1.9.2 (73a4017), com fallback para o streaming quando
  o decoder recusa e `=check` comparando os dois (usa o streaming).
  Runtime-only, testes de igualdade byte a byte e recusas. Sem ganho
  declarado sem A/B na mesma rota.
- `CLANCY_STREAM_LOG=1` (opt-in, padrao desligado): a linha de minuto do
  session watch termina com as figuras de streaming (pool uso/orcamento e
  origem, recusas do minuto budget/room, zona de pressao 0-3, requests
  DirectStorage do minuto com tempo medio desde o Submit, texture
  upgrades/frame), adaptado do Clancy 1.9.2 (784fefa) aos contadores
  locais. Uma linha por minuto, sem linha nova; desligado nao conta nada.

### Vodka v0.7.6 + Vodka RDNA v1.4.1-pre.3/.4: logger assincrono, thin_wait, prioridade demand e view log (opt-in)
- Equivalentes conferidos mecanismo a mecanismo: prioridade por epoca
  do pipeline::make, boost/retry/reclaim do DirectStorage, detile em
  batch/job-list, copy queue coalescida, query chunks, heap upload e
  audio em cores rapidos ja existiam no BIGBIG (varios ligados); o
  contra-relato de CPU saturada/textura tardia da 0.7.6 desaconselha
  mexer em prioridade/workers sem contador nosso.
- `CLANCY_LOG_ASYNC=1` (opt-in, desligado): eventos de log formatados
  vao para uma thread escritora por fila limitada (4096 eventos), fora
  da thread que loga (submit/recording); fila cheia descarta e conta,
  nunca bloqueia quem loga; se a thread nao subir, volta ao escritor
  sincrono. Perda possivel do que estiver na fila se o processo morrer.
- `CLANCY_THIN_WAIT_STATS=1` (opt-in, so contadores): thin_wait da
  submissao (sono no condvar esperando traducao), traducao inline e
  esperas externas, linha info a cada 5 s; a espera de pipeline::make
  ja tinha contador. Desligado: nenhum relogio lido nesses caminhos.
- Vodka RDNA conferido (v1.4.0 Fast-FP Navi 48, pre.1 TLAS lifetime,
  pre.3 prioridade demand/FG, pre.4 heap-pass paralelo/stripes/view
  log 32768, commits main 16/12 warm preload por VRAM): stripes
  (64 locks + modos 1/2), JOIN_EDGES, amdgen Navi 48, holds de RT e
  cap de drawn ja existiam; heap-pass paralelo, warm cap e DS yield
  ficaram fora (invasivo/colide com o port Clancy); FG nao conta FPS.
- `CLANCY_THIN_PRIORITY=demand` (opt-in; padrao `above`, o de antes):
  tradutores thin em prioridade normal, sobem para acima do normal
  so enquanto uma submissao drena ou a gravacao em maos e a que ela
  espera. `CLANCY_VIEW_LOG=<4096..32768>` (padrao 4096, o de antes):
  log de mudancas de copias host que o heap pass consulta; maior
  evita o fallback de varrer todos os slots numa rajada.
- Runtime-only no manifesto; nenhum tuning ligado, nenhum ganho de
  fps/textura declarado sem A/B na mesma rota sem Frame Generation.

### larp-amd amd-4.7.4 seletivo conferido
- Conferido mecanismo a mecanismo contra o codigo atual: mip do console
  sem bias extra da camada (+ WARN de dupla contagem), `pipeline_wait`
  com orcamento/repeat/contadores, shaders ray-walking substituidos por
  host ray queries (sites + replacements), audio em threads dedicadas
  (+ `CLANCY_AUDIO_PROBE`) e sombra `wave_lanes=32` (regras lane-pair/
  wave-wide + `CLANCY_HOST_WAVE`) ja existiam; nada disso foi refeito.
- Unica peca nova: `CS_DistanceWindowEmissivesCulling` entra na cadeia
  `CLANCY_CULL_FIRST` (ja ligada, runtime-only): espera integral do
  pipeline e isencao do `CLANCY_SKIP_PIPELINES`, contra janela acesa
  piscando com contagem velha. Docs de `CLANCY_CULL_FIRST` e
  `CLANCY_HOST_WAVE`/`CLANCY_HOST_MAX_WAVE` adicionadas.
- Nenhum tuning ligado, nenhum ganho declarado sem benchmark mesma rota.

## V3.11 - mineracao Zer0/larp-amd: equivalentes conferidos, probes opt-in
- Conferido mecanismo a mecanismo: DRED, residency priorities, fed GPU
  upload (GPU_UPLOAD/ReBAR confirmado), texheap e perf_flags ja existiam
  no BIGBIG, varios ligados por padrao. Async resident e fast search do
  allocator sao os unicos portes reais, e entram atras de gate medido.
- `CLANCY_RESIDENCY_PROBE=1` (opt-in, so contadores): criacoes committed
  read-only cronometradas + contagens por tier a cada 30 s. Gate do async
  resident: >= 0,5 ms/frame mediano dirigindo.
- `CLANCY_TEXHEAP_PROBE=1` (opt-in, so contadores): tempo de colocacao
  D3D12MA + livre preso nos heaps a cada 30 s. Gate do fast search.
- Escada `minezer0-ab.ps1`: baseline fixa DRED=1/residency=1; celulas
  dred-off, residency-off/probe, texheap-probe/16, heap-coalesce-off,
  fed-off, card-times, um fator por vez com restore.
- Nenhum tuning ligado, nenhum ganho declarado sem benchmark mesma rota.

## V3.10 - guardrails e probes de FPS (tudo opt-in, nenhum tuning ligado)
- **Mip bias (guardrail, sem mudar default):** nao havia bias extra da
  camada para remover -- o titulo ja soma o bias do upscaler (palavra 12)
  e `CLANCY_MIP_BIAS` segue desligado. Novo: WARN unico no log quando
  `CLANCY_MIP_BIAS=auto`/`auto-soft` com `CLANCY_SECONDARY_BIAS` ligado
  (dupla contagem no `auto`), nomeando as celulas que fazem sentido.
  Sampler estatico/root signature intocados.
- **`CLANCY_PIPELINE_WAIT_REPEAT=1` (opt-in, desligado):** com
  `CLANCY_PIPELINE_WAIT_MS`, pipeline grafico recorrente (pedido em frame
  anterior) pode perder para o orcamento de novo, ate 30 perdas ou 30
  frames desde a primeira; depois volta a espera integral. Lasting,
  cull e quad inalterados. Contadores no log (perdas, repetidas, teto,
  espera gasta). Sem a flag, comportamento identico ao anterior.
  Runtime-only no manifesto; editar `make.rs` esfria o manifesto uma vez
  (primeira abertura pos-build e aquecimento, nao medicao).
- **`CLANCY_AUDIO_PROBE=1` (opt-in, so contadores):** latencia/fila do
  decoder APU (ja fora do mixer, ligado por padrao), pump do XMA e
  us/submit da convolucao DSP, com linha de resumo a cada 5 s.
  Desligado: nenhum relogio lido nesses caminhos. Sem mudar threads nem
  prioridade.
- **HEAP_AHEAD nao implementado (honestidade):** o passe de buffer views
  ja e incremental 1x/frame; o gate e `picked_ms` medio < 0,5 ms/frame.
  Esse numero existia em debug e nunca chegava ao play log -- agora e
  info com 3 casas. Sem flag morta; shadow so se o numero mandar.
- **Escada A/B preparada** (`fps310-ab.ps1`, um fator por vez, restore):
  baseline regenerado do ativo so com chaves de medicao, mip,
  pipeline_wait 8/4/repeat, audio probe/XMA2, urgencia V3.8 e escada
  CPU/GPU/shader existente. Criterio: mediana -0,5 ms ou p95/1% -2 ms,
  sem Frame Generation, mesma rota.
- Nenhum ganho de fps/textura declarado sem benchmark na mesma rota.

## V3.9 ? correcao do crash da V3.8 (joinwake/stack)
- **Crash V3.8 corrigido (causa raiz simbolizada):** o jogo caia sempre
  ao sair do hold de pipelines (`0xc0000005` em `BigBig.exe+0x8e68cc` =
  `joinwake::ended+0x4c`, `movaps` com stack desalinhada). O hook do fim
  do join fica no meio de `TaskGraph_WaitAndReset`, onde o prologo ja
  alinhou o `rsp`; o thunk de entry-hook do `callhook` assumia entrada
  de funcao e chamava `ended` com a stack fora por 8 bytes. A copia da
  pilha de joins abertos (maior na V3.8) foi o primeiro spill SSE
  alinhado a estourar. Correcao: novo `callhook::hook_mid` (frame 0x80)
  para site mid-function com `rsp` alinhado, usado no fim do join, com
  teste de regressao. `CLANCY_JOINWAKE=report` NAO evitava o crash (o
  hook e colocado tambem no report); so `off`/`0` evitava.
- Nenhum ganho de fps/textura declarado sem benchmark na mesma rota.

## V3.8 — fixtex: joinwake aninhado, urgência de textura, kept honesto
- **Joinwake aninhado (correção):** o V3.7 acordava só o join mais
  externo; com a main thread dentro de outro join (100% do tempo
  medido), o wake era inerte. Agora qualquer profundidade acorda
  pelo delta novo desde a última pergunta da cadeia (watermark),
  com contadores novos (profundidade, delta fresh/growth/decay,
  stale suspeito) e os MUST BE ZERO intactos. Rollback:
  `CLANCY_JOINWAKE=report`.
- **Instrumentação (só contadores):** `CLANCY_TEX_AGE=1` ganha
  estágios (subs/frame, deferidos por cap/budget nos dois drains,
  idade em submissões, HELD por motivo, flips, retry) e
  `CLANCY_DS_STATS=1` ganha idades por estágio (enqueue→submit,
  submit→start por classe×destino×tier, landing wait/duração,
  censo atrás dos fronts, HoL idle). Sem fingir join por textura:
  dois planos, correlação por janela de tempo na mesma rota.
- **Urgência de textura (opt-in, desligado):** primeira cópia de
  um handle (placeholder na tela) vira tier 0 e pode furar fila
  só entre fronts — nunca dentro da lane — atrás de
  `CLANCY_DS_TEX_PRIO=1` (age boost 50 ms normalizado + bypass),
  `CLANCY_LANDING_PRIO=1` (landing por tier + cap 96 MiB) e
  `CLANCY_TEXEVENTS_PRIO=1` (drain por tier com head forçado).
  Um fator por vez em A/B antes de qualquer preset.
- **Retry de placeholder (opt-in):** `CLANCY_HOSTED_RETRY=1`:
  textura que falhou de ser feita tenta de novo com backoff
  (30→480 frames, 6 tentativas) e o grupo de mips espera inteiro
  em vez de descartar os bytes. Desligado: permanente, como antes.
- **Drain carry-over (opt-in):** `CLANCY_DRAIN_CARRY=1`: cap e
  budget viram allowance por frame compartilhada entre os dois
  drains (refill 2×, débito real, dívida perdoada no frame
  seguinte; progresso garantido).
- **Kept honesto (correção):** `CLANCY_KEPT_MIPS_MB` é teto real:
  `CLANCY_KEPT_AUTO` não levanta mais cap explícito (medido V3.7:
  cap 2048 + auto guardou 2.815 MB sob teto efetivo 3.328 MB).
  Presets removem `KEPT_AUTO` manual no diff e gerenciam
  `CLANCY_VRAM_GOVERNOR=shadow`; drop prefere textura liberável
  (pinned conta e não finge liberar); governador: `=1` é shadow
  (antes enforce silencioso), enforce é `=2`/`enforce`,
  proporcional por zona com streak/cooldown, shadow loga o que
  shedaria. Recomendação do launcher: upgrades 10 em todo tier
  (20 inundava a fila DirectStorage).
- `slot_counts` linear (era quadrático no drain) com cap aplicado
  só no fim (corrige 10−1=7 para 8).
- Nenhum ganho de fps/textura declarado sem benchmark na mesma
  rota, sem Frame Generation. V3 não fechada sem o teste dirigindo.

## V3.7 — Neon ao vivo: zlib-store fora, joinwake ligado, stats honesto
- **DirectStorage (P0 medido):** `CLANCY_ZLIB_STORE=1` saiu dos
  presets e da config (preset remove a flag manual no diff): 93-97%
  dos pedidos sao zlib (malha/terreno/animacao) e o store custava
  2,3-4,4 ms/pedido contra 0,53-0,57 ms de leitura+inflate, com fila
  de 656 ms a 2,28 s. O store continua para BCPack (textura).
- **Joinwake (P0 medido):** `CLANCY_JOINWAKE=report` provou
  2.600-3.777 stalls da main thread a cada 30 s com os contadores
  MUST BE ZERO em 0; presets e config promovem para `=1`.
- **Detile batch:** `CLANCY_DETILE_BATCH_STATE=1` +
  `CLANCY_DETILE_BATCH_SMALL=1` na config ativa/perfil V37 e no
  preset turbo (experimental), para aliviar o landing e o
  on-GPU de 2,4-5,0 ms; presets nao-experimentais nao ganham flag
  nao medida. Drain segue 12 MiB (8 so em A/B se on-GPU > 2 ms).
- **Stats (bug V3.6):** o tempo de fase era thread-local e o
  `finished` migrou para o landing: tempo de textura vazava para o
  proximo pedido plain e o RUNNING misturava I/O + landing. Agora o
  `Spent` viaja no job, e a saturacao separa io / landing queued
  (pico/teto 64, fallbacks por fila cheia) / landing running.
- Nenhum ganho de fps declarado sem benchmark na mesma rota.

## V3.6 — Neon forense: textura/render/animação (DirectStorage + drain)
- **DirectStorage (P0):** workers 4 below-normal → 6 em prioridade
  normal em CPU ≤12 threads (a fila única de textura/geometria/
  animação estava faminta atrás das threads do título); teto de
  idade `CLANCY_DS_AGE_BOOST_MS` padrão 200 ms (`=0` desliga);
  detile (`mips::landed`) saiu dos workers de I/O para pool
  dedicado de landing (2 workers, fila limitada 64, fallback
  inline; `CLANCY_DSTORAGE_LANDED_WORKERS=0` é o kill-switch),
  com status só depois do landing, como antes.
- **Prioridade de textura (P0):** textura nova estacionada em
  HELD agora conta como visível pelo endereço esperado (antes
  contava invisível e refill de textura já na tela furava a
  fila); `ready`/refill passa a ser "o handle já mostrava algo
  antes da mudança", não o estado da textura nova — deadline e
  boost param de inverter.
- **Drain/config (camada1):** presets e config com drain
  12 MiB/4 ms + deadline (sem smallest-first), upgrades 10,
  early threads 4, workers/idade explícitos; preset remove
  `CLANCY_DRAIN_PRIO` manual no diff.
- **Memória (P1/P2):** teto do kept quantizado em blocos de
  64 MiB com deadband (fim do spam de log sob o lock do MIPS);
  governador só fica vermelho por spill com uso ≥90% do budget
  (spill normal do Windows não é mais vermelho permanente);
  `GEOMETRY_WHOLE` decide uma vez pela VRAM dedicada do adapter
  (≥12 GiB) e trava a decisão — não desarma mais no meio da
  sessão quando o budget DXGI cai.
- Nenhum ganho de fps declarado sem benchmark na mesma rota.

## V3.5 — Patch grande: auditoria Neon + GPT + vodkas (bugs corrigidos, tuning em A/B)
- **Streaming (STR-01):** drain com cap não segura mais todos os
  mirrors/remakes/unbind atrás de um upload adiado: só os slots da
  textura adiada esperam (dependência por endereço; desconhecida
  continua fail-closed). `CLANCY_DRAIN_HOL_FIX=0` é o rollback.
- **VRAM (MEM-01/STR-04):** governador de pressão
  `CLANCY_VRAM_GOVERNOR` (shadow por padrão: loga zona
  85/92/97% + spill shared>512 MB, não age; `=1` enforce opt-in
  derruba kept na zona vermelha, teto 256 MB por olhar); log do
  teto efetivo do kept (não só o cap).
- **CPU (CPU-01/09/10, BUG-01/03, PAC-01):** workers DirectStorage
  teto 4 em CPU ≤12 threads e presets sem
  `CLANCY_DSTORAGE_PRIORITY=normal` (voltam a below-normal);
  ValueWait no present espera até 2 ms antes de forçar; escrita
  bottom-of-pipe acorda waiters (timeout do fence 1→5 ms); sem
  `Sleep(0)` em frame atrasado; `DEFER_LISTS=auto` ganhou o
  callsite que faltava; waitable swapchain só desliga após 3
  timeouts seguidos.
- **Injetores (CFG-01):** MFG Unlocker não carrega em GPU
  não-NVIDIA nem com mods off (`CLANCY_MFG_UNLOCKER_FORCE=1`
  força); built-in só Ada/Blackwell.
- **Telemetria (TEL-01):** schema CSV corrigido (+10 colunas de
  pool), syscall de memória a cada 15 presents, colunas novas
  `preparing_us,on_gpu_us,gpu_busy_pct` no fim do CSV.
- **Higiene:** `CLANCY_RT_NO_HITS` na identidade de shader do
  launcher (CFG-02), `[profile.dist]` fat LTO/cgu=1 com
  panic=unwind (DEP-01, A/B de build), dep morta removida,
  `try_update`, EcoQoS logado (vodka), HashSet de submit reusado.
- **Não ligado em pilha:** async compute, shader opt/F16/fast-fp/
  host-float/promote, made-ready/coalesce/thin-demand, mimalloc,
  alias share, stream_budget e o resto da escada são A/B um fator
  por vez (script `v35-ab.ps1` do relatório). Sampler Feedback,
  DirectStorage 1.4/Zstd e PSDB não plugam no asset Xbox —
  registrados com motivo, sem promessa.
- Nenhum ganho de fps declarado: NÃO QUANTIFICÁVEL SEM BENCHMARK
  (mesma rota, sem FG/vsync, metrics on). Créditos: auditoria
  Neon, pesquisa GPT, vodka 0.7.4/RDNA, Clancy e cadeia (NOTICE).

## V3.4 — Patch grande da madrugada: descriptor, boost de textura esperada, copy trim, idade DirectStorage e probe LICM
- **Descriptor (correção do crash V3.2):** recusa de slot dinâmico
  agora faz reclaim + retry 1× por frame (settle com try_lock, poll
  limitado de 2 ms), circuit breaker após 64 recusas/frame e log com
  `used/free/largest_run/kind/retire_pending/fence_lag`.
  `CLANCY_DYNAMIC_RECLAIM=0` desliga (opt-out; correção ligada por
  padrão, runtime-only).
- **Boost de textura esperada (opt-in):** `CLANCY_MIPS_EXPECTED_BOOST=1`
  (exige `CLANCY_MIPS_DRAIN=1`): tiers placeholder visível > refill
  visível > primeira cópia invisível > resto, desempate por slots
  vivos (teto 8) e escalação por idade ≥32 frames; ordena mesmo sem
  cap/budget. Ideia do Mangrove/VIr, reimplementada. Default OFF.
- **Copy trim (opt-in):** `CLANCY_COPY_TRIM=1`: cópias da copy queue
  planejadas como segmentos disjuntos (cada byte escrito uma vez
  pela última cópia), colapsando sobreposição parcial num run só sem
  barrier; fail-closed ao planner antigo em aliasing/span vazio/
  explosão de segmentos. Ideia do larp-amd-enhanced. Default OFF.
- **DirectStorage (vodka 0.7.4):** `CLANCY_DS_STATS=1` agora mostra a
  idade do pedido mais velho ainda esperando por classe (a metade
  censurada); `CLANCY_DS_AGE_BOOST_MS=250` (opt-in) dá teto de idade:
  frente esperando além do teto vence o próximo start. Default OFF.
  EcoQoS desligado e prioridade já existiam; shard de texevents e
  pular CRC rejeitados sem contador provando custo.
- **Shader:** bit LICM `65536` é probe (`CLANCY_SHADER_OPT=76031`):
  conta cadeias puras invariantes em loops naturais
  (`licm_candidates` no resumo de tradução) e não move nada — DXIL
  idêntico; o passe que move só entra se o probe mostrar candidatos
  nos programas quentes. Wave32 seletivo já existia
  (`CLANCY_WAVE32_PROGRAMS=<hash16>,...`, só compute declara
  WaveSize) e entra na escada A/B. Default segue 10495.
- Nenhum ganho de fps declarado: tudo A/B um fator por vez, mesma
  rota, sem Frame Generation/vsync, metrics on. Créditos das ideias:
  vodka, Mangrove/VIr e larp-amd-enhanced (GPL, NOTICE preservado).

## V3.3 — Itens da auditoria integral (Claude): detile seguro, drain adaptativo opt-in, TTL de heap e provas
- **Detile GPU:** a descrição do pipeline de detile recebe a root
  signature por clone com drop manual balanceado (sem
  `transmute_copy`, sem vazar referência no `ManuallyDrop`); o lock
  do pool de scratch recupera de poison com aviso no log e o contador
  de criações clampado (um panic sob o lock não recusa arena para
  sempre); o lifetime do `Prepared` está documentado ponta a ponta
  (segmento segurado pelo Arc, `buffers`/`gpu_holds` retêm raw e
  arena até a submissão — sem fence no `Drop`).
- **Drain adaptativo (opt-in):** `CLANCY_DRAIN_CAP_ADAPTIVE=1`, com o
  cap base de `CLANCY_DRAIN_CAP_MB`, segue o tempo medido do drain
  (EMA): drain rápido toma o dobro do cap, drain lento a metade,
  clamp 1–16 MiB. Runtime-only (A/B não esfria o manifest). Default
  OFF; ganho NÃO QUANTIFICÁVEL SEM BENCHMARK.
- **Heap retida:** o TTL ocioso das upload heaps retidas (já era 10 s
  + trim imediato sob pressão) virou tunável:
  `CLANCY_UPLOAD_HEAP_TTL_MS` (default 10000, runtime-only).
- **Provas que já existiam, agora com teste:** a identidade das
  shader replacements hasheia os bytes de cada arquivo (recompilar no
  lugar muda a identidade do manifest), provado por teste novo.
- **A/B preparados, nada ligado às cegas:** `CLANCY_KEPT_LRU2=1`,
  `CLANCY_SHADER_OPT=15615` (default + IDIOMS + WIDE; exige Preparar
  shaders e medir a segunda abertura) e o drain adaptativo são A/B um
  fator por vez, mesma rota, sem Frame Generation/vsync, metrics on.
  Nenhum ganho de fps declarado.
## V3.2 — Correção integral da auditoria V3: cache canônico, NO_LIVE_QUADS em AMD, RT saneado, streaming e launcher
- **Primeira abertura (leia antes):** em AMD, `CLANCY_NO_LIVE_QUADS` agora
  liga por padrão os 5 programas conhecidos e as fontes do tradutor
  mudaram: a primeira abertura compila pipelines a frio (pode levar
  muitos minutos). Use **Preparar shaders** no launcher antes de jogar
  ou medir. Rollback do comportamento: `CLANCY_NO_LIVE_QUADS=0` no extra
  (volta à forma rápida que faultava; não restaura a identidade antiga).
- **Cache/manifest:** a chave canônica cobre todos os switches do
  tradutor (+ `HOST_FLOAT`/`NO_LIVE_QUADS`/`RT_NO_HITS`): valor default,
  off explícito ou sinônimo não esfria tradução nem manifest; o
  `blob_env` do manifest usa a mesma forma canônica para todo
  `CLANCY_*`. Resolução, upscaler, frame generation, HDR e textura
  viraram runtime-only no manifest (trocar não esfria mais; a
  reclassificação pode esfriar uma vez nesta atualização).
- **RT (peças seletivas do Clancy 1.9.1):** raio com origem/direção
  infinitos, NaN ou direção zero não traça (vira miss); instância TLAS
  com transform inválida/achatada é mascarada; `CLANCY_RT_NO_HITS=1`
  é diagnóstico opt-in (imagem errada de propósito, p/ isolar
  device-removed em interiores AMD).
- **Streaming/workers:** drain de mips completa grupos posteriores do
  mesmo handle quando há cap/budget (sem starvation); default de
  recording threads 5 em CPU de até 12 threads (async compute do título
  fica ligado; `CLANCY_SUBRENDER_WORKERS=8` restaura o antigo);
  `CLANCY_KEPT_AUTO=1` opt-in sobe o teto de kept mips p/ ~3,1–4 GiB em
  placa de 16 GB; poolheap solta heaps antigas quando nenhum layout
  serve (troca de opções gráficas); DirectStorage tenta de novo por
  ~6 s e nomeia o arquivo no erro.
- **Launcher:** preset faz merge com diff e Desfazer (não destrói mais
  flag manual; Padrão = baseline de 24 flags, Streaming = baseline +
  drain/visible-prio, Turbo rotulado experimental, sem `DRED=0`);
  aviso de mudança de identidade de shader antes de aplicar/jogar;
  `--play` respeita os mesmos guards do botão PLAY; build tree e
  pacote acham `bigbig-game`/`bigbig-launcher`, recusam exe velho ou
  trocado (subsystem PE) e zip+sha256 são pareados.
- **Nota honesta:** nenhum ganho de fps declarado. A prova continua
  sendo o A/B na mesma rota, sem Frame Generation e sem vsync, com a
  textura de carros/terreno/humanos conferida dirigindo — pendente.
  `CLANCY_HEAP_AHEAD` não foi implementado (mapeado, exige desenho de
  lifetime próprio).
## V3.1 — Fix P0 de compilação (`strict_fp_insts`), blindagem e correções da auditoria V3
- **Fix P0 (`clancy-shader`):** corrigido panic `index out of bounds` em `strict_fp_insts()` (`bitcode.rs`) que travava as 8 threads `clancy-pipelines-*` quando `CLANCY_FAST_FP` estava ativo após `drop_unused_functions()` remover funções mortas.
- **Confiabilidade e estabilidade:** guarda RAII `ReadingGuard` + `catch_unwind` na thread `clancy-textures` (`texevents.rs`) impedindo deadlock no drain se `read_late` der panic; guarda RAII em `without_promote_bindings()` (`emit/mod.rs`); `CLANCY_F16_NATIVE=""` resolvendo para `Off`.
- **Warm manifest e cache de shaders:** normalização canônica (`key::canonical_switch_value`) impedindo que switches desligados explicitamente (`=0`, `report`, `10495` ou sinônimos) esfriem ~88 mil pipelines; adicionados `CLANCY_D3D12_DRED`, `CLANCY_ALLOCATOR`, `CLANCY_FG_BACKEND` e `CLANCY_UPSCALER_SCALE` em `RUNTIME_ONLY`.
- **Streaming e observabilidade:** corrigido `mips::take()` sem cap/budget para não reter o 2º grupo por handle; logs `INFO`/`WARN` consolidados no startup (`no_live_quads`, `shader_opt`, `f16_native`, `promote_bindings`, conflito `VISIBLE_PRIO` sem `MIPS_DRAIN`, `COPY_QUEUE` sob `MIPS_PARTITION`) e resumo pós-hold (`promote_summary`, `scan_rewrites`, `f16_native_summary`).
- **Launcher e empacotamento:** removidos `CLANCY_D3D12_DRED=0` e flag inerte dos presets; avisos explícitos nos 11 idiomas quando um preset substitui `extra`; suporte a `BIGBIG.exe --play`; nomes de build distintos (`bigbig-game` / `bigbig-launcher`) + verificação SHA-256 anti-colisão no `bigbig-package.ps1`.
- **Nota honesta:** V3.1 corrige o travamento e os problemas estruturais levantados na auditoria; a prova A/B completa em mundo (1 fator por vez, `metrics=on`, sem FG/VSync) na RX 9070 ainda valida os números finais.

## V3.0 — BIGBIG V3 (Sprints 1–4 completos, A/B e empacotador whitelist)
- Streaming de texturas (Sprint 1): `CLANCY_MIPS_COPY_QUEUE=1` (uploads de mip na copy queue em 3 fases, fail-closed), `CLANCY_KEPT_LRU2=1` (cache kept em 2 segmentos probation/protected), `CLANCY_DETILE_BATCH_SMALL=1` (detile em lote na GPU) e `CLANCY_MIPS_VISIBLE_PRIO=1` (priorização de mips cujo handle possui slot visível em `texevents`, sem starvation da cabeça FIFO). Tudo opt-in (`default OFF`), `RUNTIME_ONLY` no warm manifest.
- Promote bindings (Sprint 2): `CLANCY_PROMOTE_BINDINGS=1` promove leituras estáticas CBV/SRV para descritores root `space2` dentro do orçamento de 64 DWORD, isolado em `LATER_SWITCHES` (zero impacto quando desligado).
- RDNA 4 / Wave64 shader IR (Sprint 3): bit `INTERVAL_SCAN=32768` reescrito para Wave64 real (preservando `ALL = 10495` intocado) e `CLANCY_F16_NATIVE=report|1` opt-in respeitando `strict_fp_insts`.
- Frame pacing, launcher e release (Sprint 4): `CLANCY_WAITABLE_SWAPCHAIN=1` + `CLANCY_WAITABLE_LATENCY=<1..4>` opt-in com coluna `waitable_wait_ms` no CSV; guard de `cache_clean_rx` em `PLAY` e fechamento; presets de motor sem reduzir qualidade gráfica (`Padrão`, `Streaming Rápido (16 GB)`, `Turbo RDNA 4 / V3`); comparador A/B nativo de `logs\metrics-*.csv` integrado em `Suporte/Apoio` nos 11 idiomas; correção de log duplicado em `perf_flags::env_flag`; empacotador fail-closed `tools/bigbig-package.ps1` com whitelist estrita + `.sha256`.
- Medição: otimizações avançadas permanecem atrás de flags opt-in para A/B limpo na mesma rota (2560×1440, qualidade máxima, sem Frame Generation e sem VSync).

## V2.28 — candidata V3 (ainda não é V3.0): promote lê root descriptor, launcher e metrics-ab
- Promote bindings: com `CLANCY_PROMOTE_BINDINGS=1`, o emit passa a ler
  candidatos constantes de leitura fixa pelo root descriptor SRV
  `space2`, decisão tudo-ou-nada no orçamento de 64 DWORD, variante
  legada quando o conjunto não cabe e cache de tradução isolada
  (`promote_read=1`). Default OFF; flag desligada mantém a tradução
  legada. Prova hardware/debug e A/B ainda decidem adoção.
- Launcher: barra simples em 3 textos × 11 idiomas não some mais no
  unescape (ex.: `C:\Jogos`); pasta chamada `X.ini` não aparece mais
  como perfil de configuração.
- Comparador `metrics-ab`: NaN/inf não envenena mediana/JSON, draws
  inválido não quebra, `trim_frames` exato, fases `--ab` validadas e
  dropped por fase.
- Testes já verdes na integração isolada `v30-int`: gpu 840, hle 500,
  launcher 112, net 7, shader 221 + suítes menores, metrics-ab 11/11,
  0 falhas.
- Sem ganho de fps declarado sem A/B na mesma rota sem Frame
  Generation e sem o teste do Diego dirigindo com textura de
  carros/terreno/humanos corrigida. Não é V3.0 ainda.

## V2.27 — candidata V3 (ainda não é V3.0): 4 sprints integradas, tudo opt-in OFF
- Streaming: `CLANCY_KEPT_LRU2=1` (kept mips em 2 segmentos), `CLANCY_DETILE_BATCH_SMALL=1`
  (mips pequenos em lote na GPU) e `CLANCY_MIPS_COPY_QUEUE=1` (uploads de mip
  elegíveis na copy queue em 3 fases, gate 1 MiB, fail-closed; com
  `CLANCY_MIPS_PARTITION` ligado so conta). Default OFF, runtime-only.
- Promote bindings: `CLANCY_PROMOTE_BINDINGS=1` declara candidatos CBV/SRV
  constantes, orçamento 64 DWORD e parâmetros root descriptor; DXIL ainda lê
  pelo heap (instrumento, sem ganho declarado). Default OFF.
- Shader RDNA4: bit `INTERVAL_SCAN=32768` Wave64 (`CLANCY_SHADER_OPT=43263`)
  e `CLANCY_F16_NATIVE=report|1`, default OFF, cone estrito preservado.
- Pacing/launcher: `CLANCY_WAITABLE_SWAPCHAIN=1` opt-in OFF, perfis de
  configuração no launcher (11 idiomas), comparador A/B de metrics e
  empacotamento por whitelist.
- Sem ganho de fps declarado sem A/B na mesma rota sem Frame Generation e sem
  o teste dirigindo. Não é V3.0 ainda.

## V2.26 — nitidez opt-in, early maior e paridade Clancy 1.8.6
- Textura: `CLANCY_MIP_BIAS` opt-in (default OFF; `auto`, `auto-soft` ou número)
  ajusta LOD bias de samplers dinâmicos com FSR, preservando comparison,
  reduction, flat LOD e point. `CLANCY_EARLY_MOST` configurável
  (512–8192; default 4096 com `CLANCY_EARLY_AT_CREATION=1`, senão 2048).
- Paridade Clancy 1.8.6: `CLANCY_INDIRECT_PARTS` (fdd6c9d+a0f12ef, partes
  conforme tamanho de saída; em 2560x1440 segue 2), `CLANCY_COPY_SLAB=0`
  (270aaa6, válvula de VRAM) e limpador de cache de driver antigo em
  SUPORTE/APOIO (e358df3, só pastas antigas, com confirmação e recusa
  com jogo aberto; 11 idiomas).
- Quick fix: `#[test]` duplicado removido; `.gitignore` cobre artefatos RTX.
- Sem ganho de fps declarado sem A/B na mesma rota sem Frame Generation.
  Não é V3 ainda.

## V2.25 — patch Neon (5 bugs) + streaming de textura ligado
- Shader: WIDE só funde loads alinhados de 4 bytes e com prova de não
  wraparound, Phi em loop coalesce, IDIOMS respeita o cone estrito com
  FAST_FP e `CLANCY_FAST_FP=graphics` é aceito (compute blindado).
- Textura: MIPS_DRAIN × MIPS_PARTITION volta a agrupar GpuUpload entre
  handles, gpu_holds só com destino, Map com range {0,0}, joinwake
  aninhado não acorda, thin handoff respeita o bound, chave do gate de
  detile inclui tail. Kept mips automático sobe em placa de 16 GiB
  (1536–2048 MiB em vez do teto de 512) e
  `CLANCY_DSTORAGE_PRIORITY=normal` tira os workers de descompressão
  de below-normal quando pedido.
- Launcher/net: updater só lê URLs do array `assets`, pré-release
  beta1 < beta2 < final, guards de PLAY/fechar cobrem todas as tasks
  de escrita, Preparar shaders grava os INIs antes, options atômico,
  donors com fallback de API e checkout pinado por SHA; helper órfão
  de launcher anterior não diz mais "jogo aberto" (linha de comando).
- Sem ganho de fps declarado sem A/B na mesma rota sem Frame
  Generation. Não é V3 ainda.

## V2.24 — "jogo aberto" sem jogo corrigido, knobs thin/early e DEDUP_BARRIERS
- Launcher: um classificador puro único decide quem é o jogo nos dois
  detectores — PID próprio e helper registrado (`prepare-pipelines`)
  nunca contam, segundo launcher do mesmo arquivo não conta mesmo com
  caixa/`\\?\` diferentes, imagem reciclada de outro programa e
  processo já morto são ignorados, e imagem ilegível continua contando
  (lado seguro do update). As mensagens de "feche o jogo"/"já está
  aberto" agora citam PID e caminho do processo detectado, e fechar o
  jogo revalida cada PID antes de encerrar (PID reciclado não é morto).
- CPU: `CLANCY_DEFER_LISTS=auto` funciona de verdade (antes caía em
  desligado em silêncio); alias `CLANCY_THIN_THREADS` (o
  `LARP_THIN_THREADS` legado continua), `CLANCY_THIN_CHUNK=<128..4096>`
  com padrão 384 idêntico ao de antes; knobs thin, `LARP_THIN_*` e
  `CLANCY_TEXTURE_AT_CACHE` registrados como runtime-only no manifesto
  warm (A/B não esfria os pipelines) e as variáveis que faltavam
  documentadas. Sem variável nova setada, comportamento idêntico.
- Textura/shader: `CLANCY_EARLY_THREADS=<1..8>` (padrão 2, inerte sem
  `CLANCY_EARLY_TEXTURES`); passe DEDUP_BARRIERS=16384 portado da
  referência (barreiras `dx.op.barrier` redundantes colapsam dentro do
  bloco, nunca atravessando operação de memória), FORA do default —
  A/B `CLANCY_SHADER_OPT=26879` contra `10495`, segunda rodada de cada
  lado. RAW_READS não portado nesta versão (um passe por A/B); o store
  zlib já existia (`CLANCY_ZLIB_STORE=1`, opt-in) e foi só documentado.
- Testes: launcher 99, shader 230, gpu 807 e hle dstorage 44 verdes.
- Nenhum ganho de fps declarado: A/B um flag por vez, mesma rota, sem
  Frame Generation. Não é V3: textura ainda precisa provar dirigindo.

## V2.23 \u2014 100% da auditoria Neon: IDIOMS, WIDE, made_ready e progresso real
- Shader: passe IDIOMS=1024 portado (bitfield nativo, countbits, broadcast
  uniforme, joins float, derivadas quad com whole_quad; keep_first_lane
  preservado, sNaN bloqueia join) e WIDE=4096 s\u00f3 com coalesce/narrow de
  loads raw cont\u00edguos \u2014 o scan cooperativo Wave32 foi exclu\u00eddo de
  prop\u00f3sito (desperdi\u00e7a VMEM em Wave64 na RX 9070). Os dois bits ficam
  FORA do default: A/B por `CLANCY_SHADER_OPT=11519` (IDIOMS), `14591`
  (WIDE) ou `15615` (os dois) contra `10495`, segunda rodada de cada lado.
- `CLANCY_HOST_FLOAT=1` libera `host_float_bits=0b111` em AMD independente
  de `CLANCY_FAST_FP`; FAST_FP agora \u00e9 s\u00f3 graphics \u2014 compute nunca recebe
  as flags `0x1f` do writer.
- GPU: `CLANCY_OPT_MADE_READY=1` (default OFF) tira o stripe lock do
  caminho de draw com descritor pronto (AtomicU64, publish/zero Release
  auditados em toda muta\u00e7\u00e3o de slot); `CLANCY_OPT_SUBMIT_COALESCE=1`
  (default OFF) junta os 6 pre-sends da graphics queue num \u00fanico
  ExecuteCommandLists na mesma ordem; `execute_late` solta o
  `submitted.lock` antes do `relay_wait`. `CLANCY_POOL_ZEROS` conferido
  sem lacuna (flag, RUNTIME_ONLY, contador s\u00f3 quando zera de verdade).
- Launcher: Preparar shaders com progresso real \u2014 fase
  (iniciando/compilando/salvando), feitos/total (%) da fila real de
  pipelines, barra, cancelar que vence a corrida, fechar a janela
  preparando cancela em vez de deixar filho \u00f3rf\u00e3o, e exit 0 sem `done`
  vira erro vis\u00edvel, n\u00e3o sucesso falso. 6 chaves novas nos 11 idiomas.
- Testes: clancy-shader 229, clancy-gpu 805 e launcher 98 verdes.
- Nenhum ganho de fps declarado: A/B um flag por vez, mesma rota, sem
  Frame Generation. N\u00e3o \u00e9 V3: textura ainda precisa provar dirigindo.

## V2.22 — auditoria Neon por fases, Preparar shaders e DOM_LOADS
- Fase 1 integridade: updater com host pinning (só assets de
  `github.com/bignubinho/BigBig/releases/download/<tag>/`), pré-checagem
  ZipSlip/symlink no tar, parser de assets fail-closed (sem fallback de
  zip/sha256 de outro asset), guardas PLAY/update e CancelClose durante o
  swap, UTF-16 completo, tidy/rollback de `.old`, 10 vars em
  RUNTIME_ONLY/PLACES do manifesto, hitch honesto, chave BLAKE3 completa
  do gate detile, histerese de commit 4/8 GiB, trim de upload heap sob
  commit baixo.
- Preparar shaders direto no launcher (INÍCIO): prewarm de
  pipelines/shaders sem abrir o jogo, com progresso feitos/total e
  cancelar; reutiliza warm manifest e workers existentes.
- Fase 2 textura, flags default OFF para A/B um por vez:
  `CLANCY_EARLY_AT_CREATION` (early na criação), `CLANCY_DETILE_TILE8`
  ([numthreads(8,8,1)]), `CLANCY_MIPS_PARTITION` (GpuUpload→Upload→Copy→Shows)
  e `CLANCY_MIPS_DRAIN` (cap/budget/EDF/TEX_AGE também em mips, atômico
  por handle). Todas em RUNTIME_ONLY.
- Fase 3 CPU/GPU: aviso de conflito subrender>5 × async compute (default
  intacto), pilha TLS no joinwake (nested vira diagnóstico, overflow/
  unmatched no MUST BE ZERO), `CLANCY_POOL_ZEROS` portado do Clancy
  1.8.4, parser do launcher insensível a caixa, fg_backend streamline
  barrado em AMD, `CLANCY_OWNED` case-insensitive e cache offline de
  apoiadores.
- Shader: passe DOM_LOADS=8192 no otimizador IR (ALL=10495; A/B
  `CLANCY_SHADER_OPT=2303` × `10495`, segunda rodada de cada lado) e
  `CLANCY_FAST_FP` em LATER_SWITCHES. IDIOMS/WIDE ficam um por versão.
  Primeira abertura pode prewarmar uma vez.
- Testes cargo verdes: launcher, net, shader, hle e gpu. Nenhum ganho de
  fps declarado sem A/B dirigindo na mesma rota. Não é V3.

## V2.21 \u2014 medi\u00e7\u00e3o que n\u00e3o mente, launcher sem race e r\u00e1dio guiado
- `CLANCY_DSTORAGE_CACHE_CHECK` estava morta em release (exigia a feature
  `diagnostics`): o gate de igualdade do `CLANCY_FAST_BCPACK` nunca rodava
  e `checked/different=0` n\u00e3o provava nada. Agora vive em release atr\u00e1s
  da flag, desligada por padr\u00e3o, com log ao ligar. Gate v\u00e1lido em jogo:
  `CLANCY_FAST_BCPACK=1` + `CLANCY_DSTORAGE_CACHE_CHECK=1` exigindo
  `checked > 0, different = 0`.
- Knobs de DirectStorage (`STAGING_MB`, `SIDE_BY_SIDE`, `FILE_READS`,
  `CACHE_GB`, `CACHE_CHECK`) e `CLANCY_KEPT_CHECK` entraram em
  `RUNTIME_ONLY`: alternar no A/B n\u00e3o esfria o warm manifest.
- Mapa de diagn\u00f3stico `HOST_WRITTEN_AT` (lock + varredura O(n) por
  release, s\u00f3 para log debug) saiu do build release.
- Launcher: PLAY por clique agora bloqueia durante a instala\u00e7\u00e3o do update
  igual ao Enter (antes, close-on-play podia matar o swap no meio);
  `set_ini_values` l\u00ea UTF-16 como o F10, n\u00e3o apaga arquivo ileg\u00edvel e
  n\u00e3o panica com chave acentuada.
- R\u00e1dio Spotify/YouTube Music guiado em JOGO E MOD: bot\u00f5es oficiais
  Baixar VISE / ViceHook / YTMDesktop e a ordem completa de instala\u00e7\u00e3o
  (jogo fechado, loader, instalador do mod escolhendo loader e fonte,
  YTMDesktop logado em sa\u00edda inaud\u00edvel separada, "Carregar mods" ligado,
  sintonizar YT Music Radio no slot WKTT). Nada embutido nem baixado pelo
  BIGBIG; cada instalador \u00e9 o oficial, com backup pr\u00f3prio. O mod ainda
  n\u00e3o foi validado no BIGBIG: testar e medir A/B mesma rota.
- Testes: launcher 86, clancy-gpu 783 e clancy-hle 497 verdes (uma falha
  de timing do hle na primeira rodada passou isolada e na su\u00edte completa).
- N\u00e3o \u00e9 V3: textura ainda precisa provar no teste dirigindo.

## V2.20 \u2014 BCPack r\u00e1pido, prioridade demand e contador DirectStorage
- Tr\u00eas flags novas, **desligadas por padr\u00e3o** e runtime-only no manifesto
  (alternar n\u00e3o esfria cache/manifesto/store). Sem ganho declarado no jogo:
  nada foi medido dirigindo ainda, o A/B decide.
  - `CLANCY_FAST_BCPACK=1`: decoder BCPack da crate `fast-bcpack` 0.2.0
    (MIT OR Apache-2.0, cr\u00e9dito no NOTICE; auditada: sem build.rs, sem
    depend\u00eancia runtime) s\u00f3 no clancy-hle, com fallback escalar e
    `old_bc7` preservado. `bcpack.rs`, store e chaves intocados: o cache
    de textura n\u00e3o esvazia. Bench sint\u00e9tico no Ryzen 5 5600: igualdade
    byte a byte em todos os formatos/tamanhos e 3,72\u00d7 agregado em 4 MiB
    (BC7 3,40\u00d7). Igualdade em payload real \u00e9 o gate em jogo
    `CLANCY_FAST_BCPACK=1` + `CLANCY_DSTORAGE_CACHE_CHECK=1` com
    `different = 0`. Achado do bench: o decoder escalar recusa cerca de
    1 em 11 streams sint\u00e9ticos que o r\u00e1pido aceita; onde ambos
    decodificam, os bytes bateram sempre.
  - `CLANCY_THIN_DEMAND=1`: liga a maquinaria demand das thin lists que
    j\u00e1 existia mas estava inalcan\u00e7\u00e1vel pelo campo de vari\u00e1veis extras,
    com bound anti-starvation de 8 bypasses e handoff preservando
    senioridade. Sem subir prioridade nem acordar worker do t\u00edtulo.
  - `CLANCY_DS_STATS=1`: contador de satura\u00e7\u00e3o do DirectStorage s\u00f3
    contando (fila cheia bloqueando o t\u00edtulo, pico de staging, bypasses
    HoL, running vs workers). Nenhum worker novo sem n\u00famero.
  - Como testar, um fator por vez na mesma rota, segunda rodada de cada
    lado: baseline \u2192 s\u00f3 THIN_DEMAND \u2192 s\u00f3 FAST_BCPACK (ler Unpack/miss)
    \u2192 DS_STATS s\u00f3 para ler satura\u00e7\u00e3o. Rollback: tirar a flag do campo
    de vari\u00e1veis extras, sem build novo.
- Testes: launcher 85, clancy-gpu 783 e clancy-hle 497 verdes; bench
  BCPack ignorado verde (igualdade + gates de velocidade).
- N\u00e3o \u00e9 V3: textura ainda precisa provar no teste dirigindo.

## V2.19 — fila de textura com prazo, pré-voo de medição e Spotify opcional
- Quatro flags novas, **desligadas por padrão** e runtime-only no manifesto
  (alternar não esfria cache/manifesto). Sem ganho declarado: nada foi
  medido dirigindo ainda, o A/B decide.
  - `CLANCY_DRAIN_DEADLINE=1`: fila de uploads por prazo (EDF) — primeira
    cópia (placeholder na tela) antes de refill, que ganha folga de 16
    frames; FIFO de leitura e head garantido mantidos, só sob cap/budget.
    Substitui o PRIO no A/B.
  - `CLANCY_TEX_AGE=1`: idade do placeholder em release (buckets primeira
    cópia/refill e o deferido mais velho), para medir a cauda.
  - `CLANCY_DETILE_CACHE=1`: gate só-contando do cache de detile
    (repetições por hash fonte+geometria, custo de CPU small/tail e do
    hash); sem cache em disco ainda — só constrói se o gate provar.
  - `CLANCY_BLOB_FSYNC=1`: `sync_data` antes do rename do blob de pipeline
    (durabilidade pós-queda; custo na thread writer já contado).
  - Como testar, um fator por vez na mesma rota, segunda rodada de cada
    lado: baseline → só TEX_AGE → trocar PRIO por DRAIN_DEADLINE; gate
    de detile em sessão separada. Rollback: tirar a flag do campo de
    variáveis extras, sem build novo.
- Launcher: pré-voo de medição em SUPORTE/APOIO (1 clique gera snapshot de
  flags/config/hash/driver/pagefile/manifesto, baseline e diff, sem mudar
  settings) e card Spotify opcional em JOGO E MOD (detecta loader
  ViceHook/VISE, mod on/off, ini e fonte desktop; desabilitado com motivo
  quando falta algo, sem instalador embutido, sem botão morto). Textos nos
  11 idiomas.
- Correções do primeiro cargo: lifetime do diff do pré-voo e imports dos
  testes do texevents.
- Testes: launcher 85 e clancy-gpu 780 verdes; builds release dos dois
  executáveis conferidos.
- Não é V3: textura ainda precisa provar no teste dirigindo.

## V2.18 \u2014 detile GPU em lote atr\u00e1s de flag e launcher auditado
- Duas flags novas de detile GPU, **desligadas por padr\u00e3o** e runtime-only
  no manifesto (alternar n\u00e3o esfria cache/manifesto). Sem ganho declarado:
  nada foi medido dirigindo ainda, o A/B decide.
  - `CLANCY_DETILE_BATCH_STATE=1`: um run de dispatches de detile seta root
    signature + PSO uma vez por run em vez de uma vez por mip; binds de
    constantes/views de cada mip intactos.
  - `CLANCY_DETILE_SMALL=1` (s\u00f3 com `CLANCY_DETILE_WIDE=1`): piso small do
    detile GPU cai de 16 KiB para 4 KiB, ent\u00e3o mips pequenos detilam na GPU
    em vez de num worker de CPU; pode ajudar ou piorar (dispatch pequeno),
    vigiar `small`/`no-scratch` nas linhas de estat\u00edstica do detile.
  - Como testar, um fator por vez na mesma rota, segunda rodada de cada
    lado: baseline sem as flags novas \u2192 s\u00f3 BATCH_STATE \u2192 s\u00f3 SMALL.
    Conferir `on=true` na linha `perf:` da flag no log. Rollback: tirar a
    flag do campo de vari\u00e1veis extras, sem build novo.
- Launcher auditado c\u00f3digo por c\u00f3digo: campo da pasta do jogo n\u00e3o apaga mais
  a barra ao digitar; mudan\u00e7as do F10 de densidade, cap 120/240 e XeSS voltam
  ao launcher; um segundo launcher aberto n\u00e3o conta mais como jogo rodando;
  saves de pasta BIGBIG vizinha detectados; updater pareia o zip BIGBIG com o
  checksum dele e ordena pre-release antes da release; `launcher.ini` gravado
  de forma at\u00f4mica; zip de logs e limpar cache fora da thread da janela;
  mover cache mescla com o que j\u00e1 existe; anel de foco em Atualiza\u00e7\u00f5es,
  Home/End nos sliders, estado "instalando" honesto, contraste do hover do
  JOGAR corrigido, placeholder `CLANCY_NAME=` nos 11 idiomas, textos de fork
  p\u00fablico, bot\u00e3o de notas da vers\u00e3o e `launcher-crash.log` ao lado do exe.
- Testes: launcher 79 e clancy-gpu 771 verdes; builds release dos dois
  execut\u00e1veis conferidos.
- N\u00e3o \u00e9 V3: textura ainda precisa provar no teste dirigindo.

## V2.17 \u2014 top 3 apoiadores, GUARDS no shader e autosave instrumentado
- Top 3 apoiadores na doca acima de \u201cAjude o projeto\u201d, com trof\u00e9u
  ouro/prata/bronze, nome e valor; lista em SUPORTE/APOIO em cards de p\u00f3dio
  com trof\u00e9u, borda de medalha e mensagem. Lista real da branch donors,
  nenhum nome inventado; no tamanho m\u00ednimo o bloco \u00e9 omitido sem sobrepor.
- Novo passe GUARDS (2048) no CLANCY_SHADER_OPT (ALL 255\u21922303): select
  guardado lido s\u00f3 de um lado da guarda d\u00e1 o bra\u00e7o certo atrav\u00e9s de ALU
  compartilhada. A/B: CLANCY_SHADER_OPT=255 \u00d7 2303, medindo na segunda
  rodada de cada lado.
- Instrumenta\u00e7\u00e3o de autosave: tempo do submit (incl. espera do lock) e uma
  linha `game save: committed` com container/blobs/written/ms por save, para
  cruzar com long frames. Sem mudan\u00e7a de comportamento.
- Aten\u00e7\u00e3o: a primeira abertura \u00e9 prewarm frio (edi\u00e7\u00e3o no otimizador de
  shader esfria cache/manifesto uma vez) \u2014 n\u00e3o \u00e9 rodada de medi\u00e7\u00e3o.
- N\u00e3o \u00e9 V3: textura ainda precisa provar no teste dirigindo.

## V2.16 — INT_RANGE no shader e panic do mips_send corrigido
- Novo passe INT_RANGE (128) no CLANCY_SHADER_OPT (ALL 127→255): remove
  clamps/máscaras unsigned de endereço redundantes e colapsa cadeias de cast
  inteiro, só aritmética inteira exata, sem tocar memória/float. Port cortado
  sem os casos especiais de descritor. A/B: CLANCY_SHADER_OPT=127 × 255,
  medindo na segunda rodada de cada lado.
- Corrigido o panic da V2.15 no mips_send (tela preta no primeiro detile GPU):
  run GpuUpload agendado caía num match avulso unreachable; segmentação pura
  mip_steps/MipStep sem alocação, batching de 3 barriers e ordem da fila
  preservados.
- Testes: clancy-shader 181 e clancy-gpu 769 verdes.
- Atenção: a primeira abertura é prewarm frio (cache de shader e manifesto
  esfriam uma vez pela edição no otimizador) — não é rodada de medição.
- Não é V3: textura ainda precisa provar no teste dirigindo.

## V2.15 ? detile tail, early textures e switches funcionais
- Detile GPU endere?a mip tail 2D n?o-XOR (era 73% das recusas, 7,1 GiB na
  CPU) e scratch wide 4?8 arenas; barriers do mips_send em lote (3 chamadas
  por sequ?ncia em vez de 3?4 por mip).
- Early textures: teto 512?2048 e 2 threads, contra hitch de sending textures.
- Switches Ultimate Edition / Vice City Pack + Store IDs adicionais funcionais
  em JOGO E MOD, padr?o desligado; densidade e LivePix em SUPORTE/APOIO com
  Top apoiadores via branch donors (secrets s? no environment do GitHub).
- Repo agora em github.com/bignubinho/BigBig: update, donors e links
  atualizados. Updater com rollback seguro e SHA-256 obrigat?rio; Enter n?o
  dispara JOGAR com foco em campo; 26 chaves traduzidas nos 9 idiomas.
- N?o ? V3: textura ainda precisa provar no teste dirigindo.

## V2.14 — launcher profissional clean
- Abas INÍCIO, GRÁFICO, CONTROLES, JOGO E MOD, SUPORTE/APOIO.
- Grafite neutro, neon rosa/laranja/azul discreto, sem glow e sem cópia de
  outro launcher. LivePix acima do JOGAR, Atualizações ao lado do idioma,
  frase "Projeto de BigNubinho".
- Primeira release pública neste repositório, zip limpo + `.sha256`.

## V2.13 — update próprio
- Launcher verifica releases deste repo ao abrir (silencioso); botão
  Atualizações ao lado do idioma verifica e instala tudo junto.
- SHA-256 conferido antes de trocar, backup `.old`, rollback, preserva
  configuração, saves e cache. Nunca instala o Clancy oficial por cima.

## V2.12 — LivePix + pacote seletivo 1.8.4
- Botão LivePix chamativo acima do JOGAR ("Ajude o projeto").
- Backports seletivos do Clancy 1.8.4, um commit por item: lookup da faixa
  streamed, alocador de heap cheio sem varrer blocos livres, kept views e
  cópia host liberadas na hora, Ctrl tap, recaptura do mouse, farol,
  warm list preservada.

## V2.11 — densidade populacional + drain orçado + zlib store
- Pedestres e tráfego em 25/50/75/100%, padrão 100%, launcher e F10 ao vivo.
- Streaming loads (mip ainda não enviado lido de memória upload).
- Orçamento de tempo do drain: 2 ms além do teto de 4 MB, contra travadinha.
- Store zlib contra inflate repetido de pedidos só-zlib.
- Log da sessão: 32,7 fps nativos de mediana no mundo, P95 38,7 ms
  (ressalvas em docs/BIGBIG-LOGS.md).

## V2.10 — launcher original sem deformação
- Correção do layout que espremia texto e sobrepunha a doca de comando.

## V2.9 — launcher 100% original
- Layout novo (trilho + doca), reorganização própria, neon rosa/laranja/azul,
  JOGAR sempre visível. Sem copiar o launcher novo do Clancy.

## V2.8 — detile largo etapa A
- Scratch 4×16 MiB, array 2D aceito, limiar small 64→16 KiB, stats de bytes.
- Instrumentação ligada: tempos de preparing, hitch, joinwake em modo report.

## V2.7 — drain com teto e prioridade
- Teto de drain de 4 MB + prioridade (leitura primeiro, cabeça FIFO
  anti-inanição, restante menor-primeiro). Textura ~80% no teste dirigindo.

## V2.6 — anisotropia 16x + launcher neon
- Piso de anisotropia 16x opt-in, contador de recusa do detile por motivo.
- Textura ~70% no teste dirigindo.

## V2.5 — auditoria de código aplicada
- Filled levels ligando em release pela primeira vez (era no-op).
- Update upstream desligado de verdade (sem rede, sem instalar Clancy por
  cima), doação upstream fora, parser de flags único, manifesto corrigido,
  fast-FP com cone estrito, instrumentação de preparing/drain.
- Launcher clean (depois substituído pelo original V2.9/V2.14).

## V2.4 — mips read pool + workers (revertido)
- Workers de gravação 6, tradutoras thin 4 e mips read pool pioraram fps e
  textura no teste; revertido no mesmo dia. Fica o registro para não repetir.

## V2.3 — pool native + contadores de admissão
- Pool nativo opt-in e contadores provaram que o pool não era o teto
  (2,6 GB usados, zero recusas). Hipótese morta com evidência.

## V2.2 — pacote de streaming ligado
- Secondary bias do upscaler corrigido, detile GPU, arenas de upload,
  retenção de heaps, geometry whole, thin lists, filled levels, early
  textures — em paridade Series X com o oficial.

## V2.1 — correção de residência de pipelines
- `pipelines_all` compila e guarda blobs no disco sem manter tudo residente
  (a residência pesada derrubava fps e VRAM). Parser do `extra` corrigido.
- Thin lists medidas: **+4–5 fps** dirigindo. Fica.

## V2.0 — paridade
- Fork sobre a tag v1.8.3, renomeação só do visível (BIGBIG), cache e data
  próprios, identidade rosa/laranja/preto, F9 reduzido central, cullfirst,
  manifesto warm corrigido, cap de 3 workers in-world no Ryzen 5600.

## Antes do V2.0 (fundação)
- Auditoria completa da base e das linhagens (vodka, vodka-rdna, LarpCity
  1.3.1-amd, larp 4.7): thin lists, async compute atrás de flag, joinwake,
  submit ahead opt-in, arenas, detile GPU, filled levels, early textures —
  cada peça atrás de flag, com A/B e critério duro de ganho em ms.
