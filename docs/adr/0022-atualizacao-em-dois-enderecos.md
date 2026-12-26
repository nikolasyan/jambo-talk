# ADR 0022 — O app procura versão nova em dois endereços

**Estado:** aceita · v0.2.3.

## Contexto

O código deixou de ser MIT e o repositório vai ser fechado. Só que o app baixa o aviso de versão nova e o
instalador dos Releases desse mesmo repositório: com ele fechado, quem já tem o app pararia de se atualizar, e o
aviso de uma mudança de endereço não teria por onde chegar.

## Decisão

- O app pergunta em dois endereços e vale **a versão mais nova** entre os dois:
  1. `nikolasyan/jambo-talk-instaladores`, um repositório público só com os instaladores, que ainda vai ser criado;
  2. `nikolasyan/jambo-talk`, de onde as versões saem hoje.
- Um endereço que falha não atrapalha o outro. Só há erro na tela quando nenhum dos dois serve.
- A assinatura continua sendo conferida do mesmo jeito, venha o instalador de onde vier.

## Pra fechar o repositório do código, nesta ordem

1. Publicar a v0.2.3 no endereço de hoje e esperar **todos** os amigos atualizarem. Quem ficar na 0.2.2 ou antes
   só conhece o endereço antigo e teria que instalar à mão.
2. Criar o `jambo-talk-instaladores`, público, com esse nome exato: ele já está dentro do app.
3. Mudar o `release.yml` pra criar o rascunho lá, e pra pegar de lá a versão publicada que ele usa no teste de
   atualização. A permissão que o GitHub dá sozinho só vale no próprio repositório: precisa de uma chave de
   acesso só pra esse.
4. Publicar uma versão por lá e ver um app se atualizar com ela.
5. Fechar o repositório do código.

## Consequências

- Cada procura faz dois pedidos pequenos em vez de um. Enquanto o repositório novo não existe, um deles dá "não
  encontrado", e o app segue com o outro.
- O que já saiu como MIT, e as cópias que alguém tiver feito, continuam por aí.
