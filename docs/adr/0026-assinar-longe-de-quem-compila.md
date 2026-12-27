# ADR 0026 — Assinar longe de quem compila

**Estado:** aceita · depois da v0.2.5 · completa o ADR 0018.

## Contexto

O app só aceita uma atualização assinada com a chave do projeto. Compilar roda, na máquina do GitHub, código de
centenas de bibliotecas de fora, e a chave era usada nessa mesma máquina logo depois. Uma biblioteca adulterada
podia deixar algo rodando ali e copiar a chave. Com ela, dava pra assinar qualquer versão, pra sempre.

## Decisão

- O `release.yml` tem dois passos em máquinas diferentes. O primeiro compila, monta e testa o instalador, sem a
  chave e sem poder escrever no repositório. O segundo recebe só o instalador, assina e cria o rascunho.
- O segundo não instala Rust, não compila nada do app e não usa o cache de ninguém. A única coisa de fora que
  roda nele é a ferramenta que assina, presa na versão (`instalador/assinatura`), e as actions, presas num commit.
- Ele confere que chegou só o instalador da versão da tag.

## Consequências

- Uma biblioteca adulterada não alcança mais a chave. Ela ainda poderia estragar o instalador daquela versão, que
  sairia assinado: contra isso valem o `Cargo.lock`, a checagem semanal de alertas e o teste do rascunho antes de
  publicar. Mas o estrago fica numa versão só, e a chave continua boa.
- O instalador fica guardado 7 dias nas páginas da publicação, sem assinatura. O app não aceita ele como
  atualização.
- Publicar leva mais um ou dois minutos.
