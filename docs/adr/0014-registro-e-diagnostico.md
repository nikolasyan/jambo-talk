# ADR 0014 — Registro de desempenho e "Exportar diagnóstico"

**Estado:** aceita · v0.1.3

## Contexto

Os defeitos que os amigos contam ("travou", "deu eco", "a tela foi sem som") dependem do
PC e da rede deles. O log dizia o que o app fez, mas não como a chamada estava. E pedir o
arquivo por mensagem levava junto IPs e o caminho com o nome da pessoa no Windows.

## Decisão

- Em chamada, uma linha a cada 10 s vai pra `desempenho.AAAA-MM-DD.jsonl`, na pasta dos
  logs, com os últimos 7 dias. Tem a CPU e a memória do app com os processos do WebView2 e,
  por pessoa, atraso, perda, variação, taxas, quadros por segundo, resolução, travadas e o
  que limita o vídeo. Tem também o volume em que a voz e o som da tela chegam, em dB, medido na
  mesa de som do app (`levelOf`), antes do volume escolhido: o do WebRTC sai zerado, porque conta
  depois do `<audio>` mudo.
- Os mesmos números aparecem ao vivo em **Conexões › Ver números**, a cada 2 s, com medidores
  próprios pra não mexer nas contas do registro. Só mede enquanto está aberto.
- Os números são do que aconteceu entre uma linha e a outra, não desde o começo. Um vídeo
  só aparece na segunda medida em que está ligado, até 20 s depois.
- As pessoas aparecem pelos 4 últimos caracteres do id. Nada de áudio, vídeo, nome de tela
  ou IP entra no registro.
- **Ajustes › Sobre › Exportar diagnóstico** junta logs, registro e um resumo (versões,
  ajustes, aparelhos e conexão) num `.zip` em Downloads. IPs, o nome do usuário do Windows e
  o código do grupo são trocados na saída (`jambo-core/src/privacy.rs`).
- Nada sai do PC sozinho: a pessoa manda o arquivo se quiser.

## Alternativas recusadas

- **Mandar pra um servidor:** o app não tem servidor, e ninguém pediu pra ser medido.
- **Resumo direto entre os PCs:** ajuda menos que o arquivo, mexe no protocolo e mandaria dados sem
  a pessoa ver. Fica pra quando o arquivo não bastar.

## Consequências

- O nome dos aparelhos de som vai no resumo, e a tela avisa. Sem ele não dá pra investigar
  troca de microfone e de saída.
- Este registro é a linha de base da migração pro Rust: cada fase tem que ficar igual ou
  melhor que ele.
