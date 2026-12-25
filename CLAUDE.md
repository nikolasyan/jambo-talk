# Jambo Talk — notas pra quem for mexer no código

- Textos, comentários e documentação em português do Brasil.
- Tudo é Rust, sem navegador (ADR 0018). Cada parte tem um crate em `crates/`, e `docs/arquitetura.md` diz quem faz o quê.
- Rede e grupo ficam em `jambo-core`; as regras da chamada e da interface, em `jambo-app`. Os dois são testados sem tela, som ou aparelho.
- `jambo-ui` só desenha o que o `jambo-app` diz e repassa cliques. Não fala com a rede nem com aparelhos.
- `jambo-talk` é o programa final: junta as partes, sem regra própria.
- Depois de cada mudança: `bash testes/rodar.sh`. Antes de um pacote: `bash testes/rodar.sh --tudo`.
- Mensagem entre os PCs: mudar um campo que já existe quebra a conversa com quem não atualizou. Coisa nova vai numa mensagem nova, no fim da lista.
- O código do grupo nunca entra no app nem no repositório: cada pessoa digita na tela de entrada e ele fica só no PC dela (ADR 0010).
- Nenhum erro sem aviso (ADR 0016): o que falha e a pessoa sente ganha uma entrada em `crates/jambo-app/src/problems.rs`, com o que houve, por quê e o que fazer. Só escrever no registro não basta.
- Decisões novas viram um ADR em `docs/adr/`, e cada versão fecha com uma entrada no `CHANGELOG.md`.
