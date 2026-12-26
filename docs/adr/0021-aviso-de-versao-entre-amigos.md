# ADR 0021 — A versão nova chega de amigo em amigo

**Estado:** aceita · sai na próxima versão.

## Contexto

O app procurava versão nova ao abrir e a cada 6 horas. Quem já estava com ele aberto só ficava sabendo muito
depois, ou indo em Ajustes. O pedido: publicou, os apps abertos ficam sabendo na hora, sem ficar perguntando ao
GitHub de tempos em tempos.

O GitHub não tem como chamar um app no PC de alguém, e o Jambo Talk não tem servidor.

## Decisão

- **Cada PC conta pro grupo a versão mais nova que viu publicada**, na lista de números que já anuncia a cada 5 s.
  Conta só o que viu no GitHub: quem testa um rascunho ainda não avisa ninguém.
- **Quem ouve de uma versão mais nova que a sua procura na hora**, baixa e mostra a faixa. Basta uma pessoa do
  grupo saber: abrir o app ou clicar em "Procurar atualizações" avisa todos.
- **O que o amigo diz só apressa a procura.** A versão, o instalador e a assinatura vêm de onde sempre vieram. Um
  número inventado custa, no máximo, uma pergunta de 2 KB por minuto enquanto a pessoa insistir.
- A procura a cada 6 horas continua, como reserva. O app de teste não ouve nem conta.

## Consequências

- Quem publica faz um clique depois: Ajustes › Sobre › Procurar atualizações. A linha embaixo diz se a versão já
  está publicada e os amigos ficam sabendo, ou se ainda não.
- Só funciona entre quem já tem esta versão. A 0.2.2 e as anteriores ignoram o número e seguem nas 6 horas.
- Vale dentro do grupo em que a pessoa está.

## Alternativas

- **Perguntar ao GitHub a cada poucos minutos:** simples, mas é o que se quis evitar.
- **Um serviço de avisos de terceiros, chamado pelo GitHub ao publicar:** dispensaria o clique, mas todos os PCs
  ficariam ligados o tempo todo a mais um serviço de fora.
