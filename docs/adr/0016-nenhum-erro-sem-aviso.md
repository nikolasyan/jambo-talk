# 0016 — Nenhum erro sem aviso

Data: 22/12/2026 · Situação: aceita (v0.2)

## Contexto

Nos testes com os amigos, a tela ia sem som e a voz voltava sem ninguém saber o motivo. Muita falha
só ia pro log, que ninguém abre no meio de uma chamada.

## Decisão

- Toda falha que a pessoa sente aparece na tela com três partes: **o que houve, por quê e o que
  fazer**. Se a causa não é conhecida, o aviso traz o botão "Exportar diagnóstico".
- Os textos ficam juntos em `src/lib/problems.ts`, e um teste cobra as três partes de cada um.
- Erro que nenhuma parte tratou também vira aviso, em vez de sumir.
- O que o Rust percebe vai pra uma fila que a página busca. Uma queda do app deixa o motivo em
  `logs/queda.log` e é contada quando ele abre de novo.
- O que se repete sozinho, como um som que não toca, fica 10 minutos quieto depois de fechado.

## Fica só no log

- Procurar atualização sozinho e não conseguir: sem internet, já há outro aviso. Achar uma versão e
  não conseguir baixar, avisa.
- O app sem o próprio nome no mixer do Windows, os números de desempenho que não gravaram e a
  busca pela rede, que tenta de novo sozinha: nada disso tira algo da pessoa.
- Uma queda dentro do WebView2 ou do driver de som não passa pelo Rust e ainda não é contada.
