# ADR 0024 — Um som de entrada e saída só seu

**Estado:** aceita · v0.2.5 · completa o ADR 0017.

## Contexto

Os sons de entrada e saída são do grupo, e qualquer um troca. Quem queria outro só pra si tinha que impor a
escolha a todos ou voltar aos do app.

## Decisão

- Cada pessoa pode escolher um de entrada e um de saída só pro PC dela. **Vale o dela, depois o do grupo, depois o
  do app.** Um que não abre é como se não existisse.
- Fica no `settings.json`, no mesmo formato e nos mesmos limites dos do grupo (3 s, 32 KB). Não vai pra ninguém,
  nem no diagnóstico.
- "Usar os sons do grupo" desligado não desliga o seu. "Som de entrada e saída" desliga tudo, e o volume é um só.
- Vale em qualquer grupo: é da pessoa, e não do grupo.

## Consequências

- Nada muda nas mensagens entre os PCs.
- Uma versão mais antiga não conhece o campo, mas guarda ele como está.
