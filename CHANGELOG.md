# Changelog

Cada sprint fecha com uma entrada aqui. O formato segue o
[Keep a Changelog](https://keepachangelog.com/pt-BR/1.1.0/).

## [0.2.8] — 2026-12-28

Conversa com as 0.2 anteriores normalmente.

- Quem fica preso no servidor de reserva, com a imagem ruim, agora tenta por uma porta nova, e a conversa passa pro
  caminho direto sem cair. Foi testado com roteadores de verdade, mas não com os dos amigos que reclamaram. Precisa dos
  dois atualizados, e não resolve com todo tipo de roteador (ADR 0029).

## [0.2.7] — 2026-12-27

Conversa com as 0.2 anteriores normalmente.

- Esta versão ainda não conserta a imagem ruim de quem fica preso no servidor de reserva: a 0.2.6 não resolveu o caso
  de dois amigos, e esta serve pra achar por quê. Quem estiver assim deve atualizar os dois lados, ficar uns 5
  minutos na chamada e cada um mandar o "Exportar diagnóstico".
- O "Exportar diagnóstico" conta que tipo de rede o PC tem: se o roteador troca de porta, se há IPv6, se há VPN e quais
  placas de rede estão ligadas. Também diz se a tentativa de ligação direta de um chegou no outro. Não vai endereço
  de internet nenhum (ADR 0028).

## [0.2.6] — 2026-12-27

Conversa com as 0.2 anteriores normalmente.

- Dois amigos não devem mais ficar presos no servidor de reserva, com a imagem ruim, só porque um abriu o app depois do
  outro. O app espera saber o próprio endereço antes de ligar e, se mesmo assim não for direto, os dois lados
  combinam quem bate primeiro no roteador e continuam tentando, sem ninguém precisar reabrir. O conserto completo
  precisa dos dois atualizados (ADR 0027).
- O supressor Forte volta sozinho, uns 10 s depois de uma travada. Antes, uma só já trocava pelo Padrão até você
  sair do canal. O app só desiste dele e avisa se ele travar três vezes em pouco tempo ou ficar lento demais.
- O app apaga os instaladores que as atualizações passadas deixaram na pasta temporária do PC, uns 17 MB cada.
- Por dentro: a chave que assina as versões fica numa máquina separada da que compila (ADR 0026), uma checagem
  semanal procura alertas de segurança novos nas bibliotecas, e as do Forte ficaram presas na versão que funciona.
  A página de cada versão no GitHub agora mostra o que mudou.

## [0.2.5] — 2026-12-26

Conversa com as 0.2 anteriores normalmente. Traz também tudo da 0.2.4.

- Sons de entrada e saída só seus, em Ajustes › Grupo, ao lado dos do grupo todo. Só você ouve, ninguém fica
  sabendo, e eles valem mais que os do grupo (ADR 0024).
- Três supressores de ruído pra escolher em Ajustes › Áudio: Suave, Padrão (o de antes) e Forte, que limpa mais e
  pesa mais no PC. Se o PC não der conta do Forte, o app volta pro Padrão e avisa (ADR 0025).
- "Tirar o ruído desta pessoa", no volume de cada um: limpa a voz dela só aí, sem ela precisar fazer nada nem
  atualizar.

## [0.2.4] — 2026-12-26

Conversa com as 0.2 anteriores normalmente.

- A câmera e a tela não pioram nem congelam mais quando a internet entrega os pacotes fora de ordem, como em
  Wi-Fi ruim ou 4G. O app contava parte deles como perdidos, achava que a internet estava cheia e baixava a imagem
  até o fundo. Agora só conta como perdido o que não chegou mesmo. Vale pra quem manda a imagem: quem
  compartilha precisa estar nesta versão.
- A tela e a câmera ficam boas bem mais rápido quando a internet dá conta: a tela em 1080p sai do 480p em uns 4 s,
  e não 11, e chega na qualidade inteira em uns 8 s, e não 22. Também vale pra quem manda a imagem (ADR 0023).
- Mais um amigo abrindo a sua tela não derruba mais a imagem de quem já via. Antes ela caía pra um quarto da
  qualidade e levava uns 10 s pra voltar. Agora perde no máximo metade, por até 3 s, no mesmo tamanho.

## [0.2.3] — 2026-12-26

Preparação pra grupos maiores e pras próximas versões (ADR 0020). Conversa com as 0.2 anteriores normalmente.

- Quando a versão de um amigo não conversar com a sua, o app diz qual dos dois precisa atualizar. O aviso não
  pisca mais.
- A foto de perfil só vai pra quem não tem, em vez de ir pra todos a cada 30 s. Vale quando todos os que estão
  online atualizarem.
- Ver mais de 12 telas ao mesmo tempo não impede mais as seguintes de abrir.
- Quem manda mensagens demais no grupo é ignorado até parar.
- Um som avisa quando alguém do seu canal começa a compartilhar a tela. Faz parte dos Sons de interação, em
  Ajustes › Áudio.
- Volume do som de entrada e saída, em Ajustes › Áudio, de 0% a 200% e com botões pra ouvir. Só muda pra você.
- Quem está com o app aberto fica sabendo da versão nova na hora em que alguém do grupo souber dela, sem
  procurar (ADR 0021). Vale entre quem já tiver esta versão.
- A licença deixou de ser MIT: agora são todos os direitos reservados (`LICENSE`). As versões já publicadas como
  MIT continuam como estavam.
- O app procura versão nova em dois endereços, pra continuar se atualizando quando o repositório do código for
  fechado (ADR 0022).

## [0.2.2] — 2026-12-26

Os achados da revisão da 0.2.1. Conversa com a 0.2.0 e a 0.2.1 normalmente.

- O som da tela não some mais depois de um barulho alto. Na 0.2.1, com o jogo baixo, uma notificação de 1 s
  deixava ele quase mudo por mais de 2 minutos.
- Numa cena quieta depois de som normal, o volume sobe menos, e a fala volta sem susto.
- O aviso de "quase mudo" só aparece quando a galera quase não ouve mesmo, e sai sozinho se o som parar.
- No Windows 10, se o Windows impedir a cópia da tela (pedido de administrador, PC bloqueado), quem compartilha
  recebe um aviso. Se a cópia não voltar, o app tenta o outro caminho, com a borda.
- Ninguém consegue mais apagar todos os canais, nem o Geral, com uma mensagem adulterada.
- O diagnóstico de quem compartilha mostra a cada 10 s o volume do som que entrou e do que saiu, e se a tela foi
  copiada sem borda.
- Atualizada a biblioteca que lê as mensagens da rede pública (RUSTSEC-2026-0715).

## [0.2.1] — 2026-12-26

O que apareceu na primeira chamada com a 0.2.0 (ADR 0019). Conversa com a 0.2.0 normalmente.

- O som da tela que sai baixo demais do PC de quem compartilha sobe sozinho, sem estourar. Antes, com o
  programa baixo e o fone alto, quem compartilhava ouvia bem e a galera quase nada, nem em 400%.
- Tela com o som quase mudo avisa quem compartilha e diz o que fazer.
- No Windows 10, compartilhar a tela inteira não mostra mais a borda amarela. Ao compartilhar uma janela, ela
  continua: esse Windows não deixa tirar.
- O diagnóstico diz se foi a tela inteira ou uma janela, e se o som foi pedido.

## [0.2.0] — 2026-12-25

O app foi refeito por dentro, inteiro em Rust: não usa mais um navegador pra funcionar (ADR 0018). **Não faz
chamada com a 0.1.3: todo mundo precisa trocar junto.**

Novidades:

- Perfil: clicar em alguém abre a foto, o nome e um banner. Cada um edita o seu.
- Foto de perfil em GIF: ela se mexe só enquanto a pessoa fala.
- Sons de entrada e saída do grupo, iguais pra todos: em Ajustes › Grupo, qualquer um troca, ouve ou volta ao
  som do app. Em Ajustes › Áudio, cada um pode desligar e ouvir os do app.
- Cesta de jambos também com a tela de alguém expandida: o botão da fruta, nos controles, abre a cesta no canto
  de baixo.
- Lista de grupos: dá pra voltar pra um grupo sem digitar o código de novo.
- "Parar de ver" vale pra qualquer tela ou câmera, e um som avisa quando acaba a tela que você estava vendo.

Mudou:

- Se a ligação direta não fecha, a chamada passa por um servidor de reserva, em vez de não conectar.
- O som da tela é capturado pelo próprio app. Deve funcionar também no Windows 10.
- O volume da tela fica no botão direito, e não mais no quadro.
- Tirar o eco tem três opções: Automático, Sempre e Nunca.
- Nenhum erro sem aviso: o que falha aparece na tela com o que houve, por quê e o que fazer (ADR 0016).
- Num PC sem placa de vídeo, o app percebe e usa o processador direto.
- Ao mudar o tamanho da janela compartilhada, os amigos não ficam mais vendo um pedaço preto se o PC estiver
  ocupado.
- Se o app cair, ele tenta abrir de novo sozinho, e o motivo vai no "Exportar diagnóstico".
- Banner, GIF e sons vão pros amigos em pedaços, devagar, pra não atrapalhar a voz (ADR 0017).

Sai:

- Leitores de tela ainda não funcionam nesta versão.

## [0.1.3] — 2026-12-22

Os ajustes depois do primeiro teste com os amigos.

- Eco: quem usa caixa de som e escolheu uma saída diferente da padrão do Windows podia
  devolver a voz de todo mundo. O cancelamento de eco escutava a saída errada.
- Ouvir a própria voz dentro da tela de alguém: no Windows 10, compartilhar uma janela mandava o som
  do PC inteiro, com a voz da galera. Agora ela vai sem som, com aviso. O mesmo vale pra janela do próprio
  app e pra do programa que o abriu, em qualquer Windows.
- A opção de áudio já vem ligada na janela em que se escolhe a tela. Antes vinha desligada, e era
  fácil compartilhar sem som sem perceber.
- Tela sem som agora avisa quem compartilha e diz o motivo: a opção de áudio ficou desligada,
  o PC está no Windows 10 (o WebView2 só separa o som dos programas no 11) ou o Windows não
  separou o som.
- O volume da tela de cada pessoa fica sempre à vista no quadro dela e vai até 400%; antes a barra
  só aparecia ao passar o mouse e parava em 200%. Uma tela que chega sem som mostra "Sem som".
- Trocar de aparelho no meio da chamada: com "Padrão do Windows", o app vai atrás do
  microfone novo quando o padrão muda. Um aparelho escolhido que foi desconectado volta a ser
  usado quando reaparece, e saída desconectada avisa e passa pra padrão em vez de ficar muda.
  Ajustes mostra o que está em uso.
- Quem está assistindo: um olho com o número no quadro da tela, visível pra todos do canal, com
  os nomes ao passar o mouse e as fotos no modo expandido. Quem deixa o Jambo Talk escondido
  por mais de 30 s sai da conta.
- Sons de interação: curtos, ao ligar e desligar coisas, ao abrir uma tela e quando alguém
  começa ou para de ver a sua. Dá pra desligar em Ajustes › Áudio.
- No apertar pra falar, a borda fica acesa enquanto a tecla está apertada, mesmo em silêncio, e
  acende na hora também pros outros. Com o microfone aberto, continua só com som.
- Registro de desempenho das chamadas, só neste PC, por 7 dias, e "Exportar diagnóstico" em
  Ajustes › Sobre, sem IPs nem o código do grupo (ADR 0014).
- "Ver números" em Conexões: ao vivo, por pessoa, as taxas, a resolução e os quadros do vídeo, o que
  limita a qualidade e o volume em que a voz e o som da tela chegam, mais o processador e a
  memória do app. Um jogo baixo aqui já saiu baixo de quem compartilha.
- O atraso em Conexões vinha às vezes de um caminho antigo da rede, já sem uso.
- O aviso de câmera que não abriu ficava na tela mesmo depois de ela abrir, e "Copiado!" aparecia mesmo
  sem copiar o código do grupo.
- Procurar atualização pelo botão no meio da procura automática baixava a versão duas vezes.
- Por dentro: "quem está assistindo" saiu do arquivo da chamada, um teste confere se o front, o Rust e a
  documentação têm os mesmos comandos, e os testes do app do Windows rodam também no GitHub.
- Conversa com a 0.1.2 nos dois sentidos. Quem não atualizou só não mostra a borda rápida nem
  aparece como espectador.

## [0.1.2] — 2026-12-19

- Som de entrada e saída: um aviso curto quando alguém entra ou sai do canal em
  que você está, inclusive você. Quem entra são três notas agudas subindo; quem
  sai, duas mais baixas descendo. Eles tocam mesmo com o microfone abrindo ou fechando
  na mesma hora (ADR 0013). Dá pra desligar em Ajustes › Áudio, e com o áudio
  desligado ele não toca.
- A tela pode ir com som, em estéreo: de uma janela, só o som daquele programa;
  da tela inteira, o som do PC sem a voz da galera (ADR 0012). Quem compartilha
  liga a opção na janela em que escolhe a tela, e o quadro mostra "com som" ou
  "sem som".
- Volume próprio pro som da tela de cada pessoa, de 0 a 200%, no canto do quadro
  ou com o botão direito. Não mexe no volume da voz.
- "Dividir telas": com duas ou mais telas compartilhadas, todas ficam do mesmo
  tamanho no modo expandido. Clicar numa delas dá destaque só a ela.
- "Só quem compartilha": esconde os quadros de quem está sem câmera e sem tela.
  No modo expandido essas pessoas viram só a foto, por cima da imagem.
- Cesta de jambos: num canal, o jambo do logo mostra e esconde a cesta no pé da
  lista de pessoas. Pegue um, arraste e solte no embalo pra arremessar num
  quadro. Quem está no canal vê o jambo estourar; se errar, ele despenca no
  fundo. Dá pra desligar em Ajustes › Interface.
- Uma surpresa na Terra do carregamento, pra quem clicar nela.
- O jambo ficou com cor de jambo: carmim com sombra vinho e cabinho marrom, no
  ícone, na logo, no carregamento, na cesta e nos respingos. Antes era rosa.
- A setinha das listas de Ajustes não fica mais colada na borda.
- A foto de quem ainda está conectando não aparece mais por trás da animação.
- Quem para de compartilhar é esquecido na hora pela conexão dos outros; antes a
  imagem velha ficava guardada até a próxima.
- Quando o PC engasga e perde avisos da rede, o app segue no grupo em vez de cair
  e esperar pra reconectar, e relê quem está conectado.
- Ligar e desligar a tela ou a câmera muitas vezes na mesma chamada não trava mais
  o vídeo. Antes, depois de umas 8 vezes, a imagem parava de chegar nos outros.
- Duas pessoas que ligam câmera ou tela quase no mesmo instante não ficam mais sem
  ouvir uma à outra. A voz sumia de um dos lados, com a conexão dizendo que estava
  boa; agora a dupla reconecta sozinha, com um corte rápido.
- Sair do canal enquanto a câmera ou o seletor de tela está abrindo não deixa mais
  a captura ligada, e dois cliques seguidos não abrem duas câmeras.
- A voz não cai mais quando só os avisos da rede falham: se a conexão direta com a
  pessoa está boa, a conversa continua.
- Quem fecha ou atualiza o app sai do canal dos outros na hora, e não 15 s depois.
- Dá pra entrar no canal sem microfone, só ouvindo, e tentar abrir ele depois pelo
  botão. Se o microfone for desconectado no meio, o app passa pro padrão do Windows,
  no mudo, e pede um clique pra você voltar a falar.
- Só conversa com você quem está no seu canal: uma mensagem atrasada não abre mais
  conexão com quem está fora.
- O volume 100% agora é o volume original. Antes o app subia 2,3 dB, então a galera
  pode parecer um pouco mais baixa.
- Silenciar o som da tela de alguém e religar volta pro volume de antes, e "Parar de
  ver" corta o som na hora.
- Nas janelinhas, o Tab não alcança mais a tela de trás, e selecionar um texto
  arrastando pra fora não fecha nem apaga o que foi digitado.
- Canais novos chegam nos amigos mesmo depois de muitos apagados, e quem mudou um
  canal com a hora do PC errada volta a ficar igual aos outros ao acertar ela.
- Um arquivo preso ou estragado não faz mais você virar outra pessoa pro grupo nem
  impede o app de abrir por causa da lista de amigos. O arquivo ruim fica guardado.
- Trocar de grupo acontece inteiro ou não acontece: uma falha no meio não mistura
  mais os canais dos dois.
- Se o Windows não deixar escutar o botão lateral do mouse, o app avisa.
- O instalador também tem o ícone do jambo.

## [0.1.1] — 2026-12-19

Correções do que a galera relatou no primeiro dia de uso.

### Conexão

- O app confere a hora do PC. Se ela estiver errada, avisa quanto e abre o
  ajuste de Data e hora do Windows: com a hora errada ninguém se acha
  (ADR 0011). O teste também aparece no diagnóstico.
- Aviso por cima dos canais quando há problema de conexão, com o motivo e o
  que fazer: sem internet, relógio errado, rede bloqueando, conexão caída ou
  muito tempo sem achar ninguém.
- "Tentar de novo" recomeça a busca do zero, inclusive enquanto o app ainda
  está procurando. A busca também recomeça sozinha quando a hora do PC é
  acertada, quando a internet volta e ao digitar o mesmo código de novo.
- Quem estava com o relógio adiantado, acertou e reabriu o app não fica mais
  invisível pra quem já tinha visto essa pessoa.
- Duas pessoas no mesmo canal não ficam mais paradas em "Conectando…" quando
  uma mensagem se perde: o app insiste a cada 10 segundos.
- Duas pessoas que entram no canal no mesmo instante não travam mais em
  "Conectando…": as ofertas das duas se cruzavam e, no Chromium, uma delas
  parava de procurar caminhos de rede.
- Botão "Conexões" no alto do canal: mostra a sua conexão com cada pessoa, com
  atraso, perda de som, há quanto tempo e o motivo provável quando não conecta,
  e um "Tentar de novo" só com ela.

### Ajustes

- Separados por assunto: Grupo, Áudio, Vídeo, Interface e Sobre.
- Botão "Aplicar": confirma o que deu certo e mostra o motivo do que falhou.
  Fechar com mudança pendente pergunta se quer aplicar ou descartar.
- Testar o microfone, com uma barra que se mexe com a voz, e testar a saída de
  som, antes de aplicar e mesmo fora da chamada.
- Opção "Cortar sons baixos", desligada por padrão: fecha o microfone quando o
  som é baixo demais pra ser fala, como mastigação, com ajuste de
  sensibilidade.
- Criar um grupo novo e voltar pra tela inicial (nome, foto e código) por
  dentro do app. Na tela inicial, criar grupo virou um botão.

### Vídeo

- Opção "Ver tela e câmera só quando eu clicar", em Ajustes › Vídeo, desligada
  por padrão. Ligada, o vídeo de cada pessoa só chega depois do clique no
  quadro, e "Parar de ver" desliga de novo. Quem compartilha nem envia o vídeo
  pra quem não clicou, o que economiza internet e processador dos dois lados.
- A câmera ou a tela de alguém não fica mais sem aparecer quando duas mensagens
  da conexão chegam coladas, e se uma se perder o app manda de novo.
- Com muitos quadros, o de cima não fica mais cortado.

### Outros

- Com uma tela ou câmera em destaque, um botão no canto minimiza os quadros de
  baixo: a imagem ocupa o espaço e fica só a foto de cada um por cima dela, com
  o anel de quem fala e o símbolo de microfone desligado.
- O microfone que não abre diz o motivo certo, e um microfone escolhido que
  sumiu vira o padrão do Windows.
- Microfone estéreo com o supressor de ruído ligado não sai mais com o volume
  pela metade.
- No apertar pra falar, o "Segure a tecla pra falar" fica só no centro da
  chamada, e não mais embaixo do seu nome.

## [0.1.0] — 2026-12-18

### Revisão de segurança

- O código do grupo não vem mais dentro do app, onde qualquer um que baixasse
  o instalador público podia achar. A tela de entrada pede o código, com um
  botão pra criar um novo, e ele fica salvo só no PC. Em Ajustes dá pra ver,
  copiar e trocar de grupo (ADR 0010).
- Mudança de canal com o relógio mais de 5 minutos no futuro é ignorada, pra
  um PC com o relógio errado não travar os canais de todo mundo.
- A foto de perfil só é aceita se for imagem JPEG, PNG ou WebP, venha da tela
  ou da rede.
- A janela do app ganhou uma política de segurança de conteúdo (CSP) que só
  deixa carregar o que é do próprio app. O que ela barrar vai pro log.

### Ajustes do primeiro teste

- A foto de perfil na tela de entrada ganhou um ícone de "adicionar imagem"
  no lugar da câmera de vídeo.
- O app começa só com o canal Geral. Qualquer um cria, renomeia e apaga
  canais e renomeia o grupo; a mudança chega pra todo mundo e fica salva em
  cada PC, mesmo pra quem estava offline (ADR 0006).
- Se a conexão com o grupo cai, o app refaz sozinho, com a contagem
  regressiva na tela e um botão de "Tentar agora".
- Enquanto ninguém responde pela DHT, o app tenta falar direto com quem já
  apareceu antes.
- Tela de diagnóstico de conexão: internet, servidor de reserva, DHT, grupo,
  STUN e microfone, cada um com o que fazer se falhar. Abre depois da tela
  de entrada e pelo status na barra de canais (ADR 0007).

### Sprint 2 — Atualizar sozinho

- Atualização automática pelo plugin do Tauri: o app confere os Releases do
  GitHub, baixa a versão nova, confere a assinatura e oferece reiniciar.
- O release do GitHub Actions assina cada versão e publica o `latest.json`.

### Pedidos do teste de 18/12

- Escolher a qualidade da câmera e da tela (fluida a 60 quadros, alta,
  média ou leve) pela setinha ao lado do botão ou em Ajustes, antes ou
  durante o envio. Cada qualidade limita resolução, quadros e banda
  (ADR 0004).
- Fechar a janela deixa o app rodando na bandeja do Windows, online e na
  chamada. "Sair" no menu do ícone fecha de verdade. Abrir o app de novo traz
  a janela que já estava aberta (ADR 0008).
- Log em arquivo, um por dia, guardando 7 dias, com o que o Rust e a tela
  registram: estado da conexão, testes do servidor de reserva e da DHT,
  amigos que entram e saem, avisos e erros. O botão "Abrir pasta dos logs"
  fica em Ajustes e no diagnóstico.
- Apertar pra falar: o microfone só abre enquanto você segura a tecla (F8 por
  padrão) ou um botão lateral do mouse, escolhidos em Ajustes, mesmo com o
  jogo na frente (ADR 0009).
- Volume de cada pessoa de 0 a 400%, só pra você, com o botão direito em cima
  dela na barra, na lista de membros ou no quadro da chamada. Um limitador
  segura os picos, pra quem foi aumentado não estourar quando grita.
- O som da chamada aparece no mixer de volume do Windows com o nome e o ícone
  do Jambo Talk, e não mais com o ícone genérico do WebView2.
- O fundo animado que segue o mouse também aparece dentro da chamada, atrás
  dos quadros, e dá pra desligar em Ajustes › Fundo animado.
- A janela abre com 1200×720, centralizada, sem esconder os botões atrás da
  barra de tarefas. As telas de entrada e de diagnóstico rolam em janela
  baixa.
- Quem está online fora de canal aparece só como "Online".
- Botão "Procurar atualizações" em Ajustes, com a versão instalada e o
  resultado: já na mais nova, baixando, pronta pra reiniciar ou sem conseguir
  conferir.
- Enquanto a conexão com alguém do canal não fecha, o quadro dessa pessoa
  mostra a animação de carregamento: a Terra girando em 3D com um jambo em
  órbita, passando na frente e por trás dela (também na abertura do app). Em
  Ajustes › Animação de carregamento dá pra trocar por uma rodinha simples.
  Se a conexão falhar, o quadro mostra "Não conectou · tentando de novo".
- Volume do seu microfone de 0 a 200%, em Ajustes.
- Entrar no canal com um clique no nome (dá pra desligar em Ajustes).
- A lista de membros da direita recolhe pela setinha do cabeçalho dela e
  vira uma faixa fina na borda, com quantos estão online, que abre de novo.
- Trocar o próprio nome e foto a qualquer hora, clicando no seu nome embaixo
  na barra de canais. A galera recebe na hora.
- Nome comprido na barra de canais termina em reticências, e o "AO VIVO" não
  quebra mais de linha. O seu nome tinha um fundo e uma borda que não eram
  dele.

### Sprint 3 — Câmera

- Ligar e desligar a câmera, com o vídeo no quadro de cada pessoa.
- Com mais de 3 câmeras no canal, todas caem pra 640×360 (ADR 0004).
- Ícone de câmera ligada na barra de canais.

### Sprint 4 — Tela compartilhada e modo expandido

- Compartilhar a tela inteira ou uma janela, com "AO VIVO" na barra e na
  lista de membros.
- Modo expandido: as colunas somem, o quadro escolhido fica grande e os
  outros vão pra uma faixa embaixo. Esc ou o botão de reduzir voltam.

### Sprint 5 — Qualidade de áudio

- Supressor de ruído RNNoise em WASM, ligado por padrão (ADR 0005).
- Voz a 64 kbps no Opus.
- Ajustes: escolher microfone, saída de som e câmera, inclusive no meio da
  chamada.

### Sprint 1 — Voz mínima

- Tela de entrada com foto e nome, salvos só no PC, sem conta.
- Identidade de cada PC: uma chave do iroh, criada na primeira vez.
- Os PCs se acham pela DHT do BitTorrent usando o código do grupo, sem servidor próprio.
- Presença a cada 5 segundos: quem está online, em qual canal e com o microfone ligado.
- Membros já vistos aparecem como offline quando não estão.
- Quatro canais de voz fixos: Geral, Jogatina, Só de boa e Estudos.
- Voz em malha pelo WebRTC, com a sinalização passando pelo Rust.
- Mudo, áudio desligado e anel verde em quem está falando.
- Fundo de ruído que segue o mouse, com as cores do Jambo.
- CI no GitHub Actions e release do instalador do Windows a cada tag.
