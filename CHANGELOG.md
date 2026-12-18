# Changelog

Cada sprint fecha com uma entrada aqui. O formato segue o
[Keep a Changelog](https://keepachangelog.com/pt-BR/1.1.0/).

## [Não lançado]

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
