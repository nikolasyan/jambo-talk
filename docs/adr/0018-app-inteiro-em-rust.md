# ADR 0018 — O app inteiro em Rust, sem navegador

**Estado:** aceita · v0.2.0 · substitui a 0001 e, na voz e no vídeo, a 0003 e a 0004

## Contexto

Até a v0.1.3 as telas, a voz e o vídeo rodavam no WebView2, pelo Tauri. O navegador decidia coisas que o app
não alcançava: o som de cada programa no Windows 10, o volume dos avisos, o tira-eco e a reconexão.

## Decisão

- As telas são em iced, a voz e o vídeo vão direto pelo iroh, e tudo roda num programa só (`crates/jambo-talk`).
- `src`, `src-tauri` e o que era do Svelte saíram do projeto. Continuam na tag `v0.1.3`.
- O executável, a pasta de dados, a chave da atualização e as entradas do instalador são as da v0.1.3, pra
  versão nova passar por cima dela.
- A biblioteca do C vai dentro do programa (`.cargo/config.toml`).

## Consequências

- **A 0.2 não faz chamada com a 0.1.3.** A antiga aparece na lista, com o aviso de que precisa atualizar. Todos
  trocam juntos.
- **Voltar pra 0.1.3 é reinstalar.** A atualização automática só procura versão mais nova. Os arquivos que a
  0.2 grava só ganharam campos, que a 0.1.3 ignora: nome, foto, grupo e canais continuam. Banner, GIF e sons do
  grupo ela não mostra.
- Leitor de tela deixa de funcionar: na 0.1.3 ele vinha do navegador.
- Do Tauri ficou só a ferramenta que assina as versões, usada na publicação (`instalador/assinatura`).
- O teste `testes/eco-da-tela`, que dependia da página, saiu. A prova de que a voz fica fora do som da tela
  precisa ser refeita com este app, ouvindo.
