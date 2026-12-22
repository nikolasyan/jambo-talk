# Jambo Talk — notas pra quem for mexer no código

- Textos, comentários e documentação em português do Brasil.
- `crates/jambo-core` não depende do Tauri: toda regra de negócio fica lá e é testada com `cargo test -p jambo-core`.
- `src-tauri` é uma camada fina: comandos em `commands.rs`, eventos repassados em `lib.rs`.
- O front só fala com o Rust por `src/lib/api/`. Telas leem os stores e chamam ações; não chamam `invoke` nem mexem no WebRTC.
- Os tipos em `src/lib/api/types/` são gerados pelo ts-rs: mude o Rust e rode `pnpm types`, nunca edite à mão.
- Antes de subir: `cargo fmt`, `cargo clippy -p jambo-core --all-targets -- -D warnings`, `cargo test -p jambo-core`, `pnpm check`.
- O código do grupo nunca entra no app nem no repositório: cada pessoa digita na tela de entrada e ele fica só no PC dela (ADR 0010).
- Nenhum erro sem aviso (ADR 0016): o que falha e a pessoa sente ganha uma entrada em `src/lib/problems.ts`, com o que houve, por quê e o que fazer, e chama `alerts.show`. Só `console.warn` não basta.
- Decisões novas viram um ADR em `docs/adr/`, e cada sprint fecha com uma entrada no `CHANGELOG.md`.
