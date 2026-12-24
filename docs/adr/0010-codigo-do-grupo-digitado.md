# ADR 0010 — Código do grupo digitado, não embutido no app

**Estado:** aceita · revisão de segurança de 18/12 · substitui a parte do
código do grupo do ADR 0002

## Contexto

Até aqui o código do grupo entrava no app na hora do build, vindo de um
secret do GitHub. Só que o código fica escrito dentro do `.exe`, e o `.exe`
vai pros Releases de um repositório público: qualquer pessoa baixava o
instalador e entrava no grupo, ou tirava o código de dentro dele. O secret não
protegia nada.

## Decisão

- O app não traz código nenhum. Na tela de entrada, quem cria o grupo gera um
  código novo (16 letras aleatórias, 80 bits) e manda pra galera; cada um cola
  o código recebido.
- O código fica salvo só no PC (`profile.json`). Sem código, o nó liga a rede
  mas não entra em grupo nenhum: fica esperando.
- Em Ajustes o código aparece escondido, com mostrar e copiar, e dá pra
  trocar de grupo. Trocar esquece os canais, os membros e a presença do grupo
  antigo.
- O núcleo recusa código com menos de 12 letras.
- O instalador e a atualização automática continuam públicos no GitHub, sem
  segredo nenhum dentro.

**Mudou em 24/12/2026:** trocar não esquece mais o grupo antigo. Ele fica no
`groups.json`, com o código, os canais e os membros, e aparece em Ajustes ›
Grupo pra voltar com um clique. A pessoa pode apagar cada um. O diagnóstico
exportado sai sem nenhum desses códigos.

## Consequências

- Quem tem o código entra no grupo, como antes. A diferença é que agora só
  tem o código quem recebeu da galera.
- Se o código vazar: gera um novo, manda pra galera e cada um troca em
  Ajustes. Não precisa lançar versão nova.
- Quem instalou uma versão antiga cai na tela de entrada de novo pra colar o
  código, com o nome e a foto já preenchidos.
- O secret `JAMBO_GROUP_CODE` não é mais usado.
