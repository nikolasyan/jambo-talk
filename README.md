<p align="center"><img src="assets/app-icon.png" width="96" alt=""></p>

# Jambo Talk

Voz, câmera e tela pro nosso grupo de amigos, no estilo do Discord, mas sem
servidor: os PCs se acham sozinhos e conversam direto entre eles. Feito em
Rust com Tauri, com a identidade do Jambo Sticker Maker.

> **Estado:** Sprint 1, só voz. Câmera e compartilhamento de tela vêm nos
> próximos sprints.

## Como funciona, em uma frase por parte

- **Achar os amigos:** cada app entra num tópico do [iroh-gossip](https://github.com/n0-computer/iroh-gossip) e procura os outros na DHT pública do BitTorrent usando o código do grupo ([distributed-topic-tracker](https://github.com/rustonbsd/distributed-topic-tracker)).
- **Quem está online:** a cada 5 segundos, cada app anuncia nome, canal e microfone, em mensagens assinadas.
- **Voz:** o WebRTC da webview conecta cada pessoa do canal com cada outra; o Rust só leva as mensagens de apresentação.
- **Ninguém precisa ficar ligado:** quem abre o app primeiro fica online sozinho, e os outros aparecem conforme chegam.

Detalhes em [`docs/arquitetura.md`](docs/arquitetura.md) e nas decisões em [`docs/adr/`](docs/adr/).

## Rodar no seu PC (Windows)

Precisa de:

1. [Rust](https://rustup.rs) (stable).
2. [Node.js 22](https://nodejs.org) e o pnpm: `npm install -g pnpm`.
3. Visual Studio Build Tools com **"Desenvolvimento para desktop com C++"**.
4. WebView2, que já vem no Windows 10 e 11.

Depois:

```powershell
pnpm install
pnpm tauri dev
```

A primeira compilação demora alguns minutos. Na primeira vez que entrar num
canal, o Windows pede permissão pro microfone.

### Testar com dois apps no mesmo PC

Cada app guarda a própria identidade numa pasta. Com o `pnpm tauri dev`
rodando, abra um segundo app como outra pessoa, apontando `JAMBO_DATA_DIR` pra
outra pasta, em outro terminal:

```powershell
$env:JAMBO_DATA_DIR = "$env:TEMP\jambo-teste-2"
.\target\debug\jambo-talk.exe
```

## Código do grupo

O código do grupo é o segredo que faz os PCs se acharem. Ele **não** fica no
repositório: entra no build pela variável `JAMBO_GROUP_CODE`. Sem ela, o app
usa um código de desenvolvimento, bom só pra testar.

```powershell
$env:JAMBO_GROUP_CODE = "um-codigo-longo-e-dificil-de-adivinhar"
$env:JAMBO_GROUP_NAME = "Nosso grupo"   # opcional
pnpm tauri build
```

O instalador sai em `target/release/bundle/nsis/`. Todo mundo do grupo precisa
de um app compilado com o **mesmo** código.

## Lançar uma versão pela galera

1. No GitHub, em **Settings › Secrets and variables › Actions**, crie o secret
   `JAMBO_GROUP_CODE` (e, se quiser, a variável `JAMBO_GROUP_NAME`).
2. Suba a versão em `package.json`, `src-tauri/tauri.conf.json` e `Cargo.toml`.
3. Crie e envie uma tag: `git tag v0.1.0 && git push origin v0.1.0`.
4. O GitHub Actions compila e publica o instalador em **Releases**.

O instalador ainda não é assinado, então o Windows mostra um aviso do
SmartScreen: é só clicar em **Mais informações › Executar assim mesmo**.
A atualização automática entra no Sprint 2.

## Pastas

```
crates/jambo-core/   núcleo em Rust, sem Tauri: identidade, presença, sinalização
src-tauri/           app Tauri: comandos e eventos entre o front e o núcleo
src/                 front em Svelte
  lib/api/           única camada que fala com o Rust (tipos gerados pelo ts-rs)
  lib/stores/        estado: perfil, grupo e chamada
  lib/rtc/           WebRTC: malha de voz, microfone, quem está falando
  lib/components/    peças de tela
  screens/           Entrar e Canais
docs/                arquitetura e decisões (ADRs)
```

## Comandos úteis

| Comando | O que faz |
| --- | --- |
| `pnpm tauri dev` | Abre o app em modo de desenvolvimento |
| `pnpm tauri build` | Gera o instalador |
| `pnpm check` | Confere os tipos do front |
| `pnpm types` | Roda os testes do núcleo e regera os tipos do front |
| `cargo test -p jambo-core` | Testes do núcleo |
| `cargo clippy -p jambo-core --all-targets` | Lint do núcleo |
