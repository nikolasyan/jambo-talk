# ADR 0005 — Supressor de ruído com RNNoise em WASM

**Estado:** aceita · Sprint 5

## Contexto

O supressor do navegador tira chiado, mas deixa passar ventilador e teclado.

## Decisão

- O microfone passa por um AudioWorklet com o RNNoise em WASM
  (`@sapphi-red/web-noise-suppressor`), num AudioContext a 48 kHz.
- O caminho é microfone → RNNoise → saída. A trilha de saída nunca muda,
  então ligar e desligar o supressor ou trocar de microfone não renegocia.
- Com o RNNoise ligado, o supressor do navegador sai, pra não tratar duas
  vezes. Cancelamento de eco e ganho automático continuam.
- O supressor vem ligado e dá pra desligar em Ajustes.
- A voz vai a 64 kbps no Opus (`maxBitrate` no sender), o dobro do padrão.

## Consequências

- Uns 300 KB de WASM a mais no app, e um pouco de CPU por pessoa só no PC de
  quem fala.
- Se o WASM falhar ao carregar, a chamada segue sem o RNNoise.
