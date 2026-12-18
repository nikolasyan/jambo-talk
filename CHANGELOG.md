# Changelog

Cada sprint fecha com uma entrada aqui. O formato segue o
[Keep a Changelog](https://keepachangelog.com/pt-BR/1.1.0/).

## [Não lançado]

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
- Volume de cada pessoa de 0 a 200%, só pra você, com o botão direito em cima
  dela na barra, na lista de membros ou no quadro da chamada.
- Volume do seu microfone de 0 a 200%, em Ajustes.
- Entrar no canal com um clique no nome (dá pra desligar em Ajustes).
- A lista de membros da direita pode ser escondida pelo botão no topo do canal.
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
