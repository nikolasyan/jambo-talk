# ADR 0001 — Tauri, Rust e Svelte

> Substituída pela ADR 0018: desde a v0.2.0 não há mais Tauri nem navegador.

**Estado:** aceita · Sprint 1

## Contexto

Queremos um app tipo Discord, leve, só pro grupo de amigos, que roda no
Windows. Ninguém quer instalar nada além do próprio app.

## Decisão

- **Tauri 2** no app desktop, com o núcleo em **Rust**.
- **Svelte 5** com TypeScript no front, dentro da webview (WebView2 no Windows).
- Áudio e vídeo pelo **WebRTC da webview**, que já traz Opus, cancelamento de
  eco e de ruído prontos.

## Consequências

- O app parado gasta bem menos memória que um app em Electron, e o instalador
  tem poucos MB.
- Durante a chamada o consumo fica parecido com o do Discord, porque o áudio e
  o vídeo rodam no Chromium do WebView2.
- Se um dia o desempenho incomodar, dá pra levar só a chamada pro Rust e
  manter o Tauri na interface. Referências no plano de desenvolvimento.

## Alternativas descartadas

- **Electron:** pesado demais pro objetivo.
- **Rust puro (Slint ou egui, webrtc-rs):** mais leve, mas uns três ou quatro
  vezes mais trabalho; fica pra depois da v1.
