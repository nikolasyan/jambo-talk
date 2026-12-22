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

## Fechar e segundo plano

O "X" da janela só esconde o app: ele fica na bandeja do Windows, perto do
relógio, online e na chamada. Um clique no ícone abre a janela de novo; pra
fechar de verdade, clique com o botão direito no ícone e escolha **Sair**.

## Logs

O app grava um log por dia (guarda os últimos 7) em
`%APPDATA%\com.nikolasyan.jambotalk\logs`. Em **Ajustes › Sobre › Abrir
pasta dos logs**, ou pelo link no diagnóstico, a pasta abre no Explorador: é só mandar o
arquivo de hoje. Pra ver mais detalhes, rode com `RUST_LOG=debug`.

**Exportar diagnóstico**, na mesma aba, junta os logs e os números das chamadas num `.zip` em
Downloads, sem IPs nem o código do grupo. Nada é mandado sozinho (ADR 0014).

## Código do grupo

O código do grupo é o segredo que faz os PCs se acharem. Ele **não** fica no
app nem no repositório (ADR 0010): na tela de entrada, quem está criando o
grupo clica em **Criar um grupo novo**, copia e manda pra galera; cada um cola
o código recebido. Ele fica salvo só no PC de cada um e aparece em
**Ajustes › Grupo**, escondido, com os botões de mostrar e copiar.

Quem tem o código entra no grupo. Se ele vazar, gere um código novo, mande pra
galera e cada um troca em **Ajustes › Grupo › Entrar em outro grupo**.

Como o app gera os arquivos da atualização automática, o `tauri build` pede a
chave que assina as versões:

```powershell
$env:TAURI_SIGNING_PRIVATE_KEY = Get-Content .chaves\jambo-talk-updater.key -Raw
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = Read-Host "Senha da chave"
pnpm.cmd tauri build
```

O instalador sai em `target/release/bundle/nsis/` e pode ir pra qualquer um:
sem o código, ninguém entra no grupo.

## Lançar uma versão pela galera

1. No GitHub, em **Settings › Secrets and variables › Actions**, crie uma vez:
   - o secret `TAURI_SIGNING_PRIVATE_KEY`, com o conteúdo do arquivo
     `.chaves/jambo-talk-updater.key` (a chave fica só no seu PC e nunca vai pro
     repositório; guarde uma cópia, porque sem ela nenhuma versão nova é aceita);
   - o secret `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, com a senha dessa chave;
   - se quiser, a variável `JAMBO_GROUP_NAME`, com o nome inicial do grupo.
2. Suba a versão em `package.json`, `src-tauri/tauri.conf.json` e `Cargo.toml`.
3. Crie e envie uma tag com essa mesma versão, com `v` na frente:
   `git tag v0.1.0 && git push origin v0.1.0`.
4. O GitHub Actions confere se a tag bate com os três arquivos e roda as mesmas
   checagens do CI. Só se tudo passar ele compila, assina e deixa o instalador e
   o `latest.json` num **rascunho** em **Releases**.
5. Baixe o instalador do rascunho, teste e clique em **Publish release**. Até
   aí ninguém recebe nada.

Quem já tem o app recebe a versão nova sozinho: o app confere os Releases ao
abrir e a cada 6 horas, baixa em segundo plano, confere a assinatura e mostra
uma faixa pra reiniciar.

O instalador ainda não é assinado com certificado da Microsoft, então o
Windows mostra um aviso do SmartScreen na primeira instalação: é só clicar em
**Mais informações › Executar assim mesmo**.

## Pastas

```
crates/jambo-core/   núcleo em Rust, sem Tauri: identidade, presença, sinalização
crates/jambo-media/  som em Rust, sem Tauri: hoje, o da tela compartilhada
src-tauri/           app Tauri: comandos e eventos entre o front e o núcleo
src/                 front em Svelte
  lib/api/           única camada que fala com o Rust (tipos gerados pelo ts-rs)
  lib/stores/        estado: perfil, grupo, chamada, ajustes e atualização
  lib/rtc/           WebRTC: malha, microfone com RNNoise, câmera, tela, testes
  lib/components/    peças de tela
  screens/           Entrar, Diagnóstico e Canais
docs/                arquitetura e decisões (ADRs)
```

## Comandos úteis

| Comando | O que faz |
| --- | --- |
| `pnpm tauri dev` | Abre o app em modo de desenvolvimento |
| `pnpm tauri build` | Gera o instalador |
| `pnpm check` | Confere os tipos do front |
| `pnpm test` | Testes do front |
| `pnpm test:ponta` | Duas pontas conversando num navegador mudo |
| `pnpm types` | Roda os testes do núcleo e regera os tipos do front |
| `cargo test -p jambo-core` | Testes do núcleo |
| `cargo clippy -p jambo-core --all-targets` | Lint do núcleo |
