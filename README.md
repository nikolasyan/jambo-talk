<p align="center"><img src="assets/app-icon.png" width="96" alt=""></p>

# Jambo Talk

Voz, câmera e tela pro nosso grupo de amigos, no estilo do Discord, mas sem
servidor: os PCs se acham sozinhos e conversam direto entre eles. Feito
inteiro em Rust, pra Windows 10 e 11.

## Como funciona, em uma frase por parte

- **Achar os amigos:** cada app entra num tópico do [iroh-gossip](https://github.com/n0-computer/iroh-gossip) e procura os outros na DHT pública do BitTorrent usando o código do grupo ([distributed-topic-tracker](https://github.com/rustonbsd/distributed-topic-tracker)).
- **Quem está online:** a cada 5 segundos, cada app anuncia nome, canal e microfone, em mensagens assinadas.
- **Voz, câmera e tela:** vão direto entre os PCs do canal, cifradas, pelo [iroh](https://github.com/n0-computer/iroh). Se a ligação direta não fecha, passam por um servidor de reserva, que não vê o conteúdo.
- **Ninguém precisa ficar ligado:** quem abre o app primeiro fica online sozinho, e os outros aparecem conforme chegam.

Detalhes em [`docs/arquitetura.md`](docs/arquitetura.md) e nas decisões em [`docs/adr/`](docs/adr/).

## Rodar no seu PC (Windows)

Precisa de:

1. [Rust](https://rustup.rs) (stable).
2. Visual Studio Build Tools com **"Desenvolvimento para desktop com C++"**, que traz o SDK do Windows.

Depois:

```powershell
cargo run -p jambo-talk
```

A primeira compilação demora alguns minutos.

### Testar com dois apps no mesmo PC

Cada app guarda a própria identidade numa pasta. Com o `cargo run` rodando,
abra um segundo app como outra pessoa, apontando `JAMBO_DATA_DIR` pra outra
pasta, em outro terminal:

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

## Montar o instalador

Precisa do [NSIS 3](https://nsis.sourceforge.io):

```powershell
cargo build --release -p jambo-talk
.\instalador\montar.ps1 -App target\release\jambo-talk.exe -Versao 0.2.0 -Saida target\instalador
```

O instalador pode ir pra qualquer um: sem o código, ninguém entra no grupo. Ele só vira atualização
automática se for assinado, e isso quem faz é o GitHub, ao lançar uma versão.

Pra um teste entre amigos sem instalar nada, `bash testes/primeira-chamada/montar.sh` monta uma pasta que abre
direto e guarda os dados ao lado dela.

## Lançar uma versão pela galera

1. No GitHub, em **Settings › Secrets and variables › Actions**, crie uma vez:
   - o secret `TAURI_SIGNING_PRIVATE_KEY`, com o conteúdo do arquivo
     `.chaves/jambo-talk-updater.key` (a chave fica só no seu PC e nunca vai pro
     repositório; guarde uma cópia, porque sem ela nenhuma versão nova é aceita);
   - o secret `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, com a senha dessa chave;
   - se quiser, a variável `JAMBO_GROUP_NAME`, com o nome inicial do grupo.
2. Suba a versão em `Cargo.toml`.
3. Crie e envie uma tag com essa mesma versão, com `v` na frente:
   `git tag v0.1.0 && git push origin v0.1.0`.
4. O GitHub Actions confere se a tag bate com o `Cargo.toml` e roda as mesmas
   checagens do CI. Só se tudo passar ele compila, testa o instalador e, noutra
   máquina, assina e deixa ele e o `latest.json` num **rascunho** em **Releases**.
5. Baixe o instalador do rascunho, teste e clique em **Publish release**. Até
   aí ninguém recebe nada.

Quem já tem o app recebe a versão nova sozinho: o app confere os Releases ao
abrir, a cada 6 horas e quando um amigo avisa, baixa em segundo plano, confere a
assinatura e mostra uma faixa pra reiniciar. Pra avisar na hora quem está com o
app aberto, depois de publicar abra Ajustes › Sobre › Procurar atualizações.

O instalador ainda não é assinado com certificado da Microsoft, então o
Windows mostra um aviso do SmartScreen na primeira instalação: é só clicar em
**Mais informações › Executar assim mesmo**.

## Alertas de segurança das bibliotecas

Toda segunda-feira o GitHub confere se alguma biblioteca do app ganhou um alerta público, e a checagem
**Alertas** falha se houver um novo. Pra conferir na hora: **Actions › Alertas › Run workflow**. Os que já foram
vistos e não atingem o app estão em `.cargo/audit.toml`, cada um com o motivo.

## Pastas

```
crates/jambo-core/   identidade, grupo, presença e o caminho da voz e do vídeo
crates/jambo-media/  som: aparelhos, tratamento da voz, som da tela
crates/jambo-video/  imagem: captura da tela e da câmera, compressão
crates/jambo-app/    regras da chamada e da interface
crates/jambo-ui/     telas
crates/jambo-pc/     o que é do Windows: tecla de falar, bandeja, atualização, registros
crates/jambo-talk/   o programa final, que junta tudo
instalador/          o instalador e o teste dele
testes/              roteiros de teste e o pacote que abre sem instalar
docs/                arquitetura e decisões (ADRs)
```

## Comandos úteis

| Comando | O que faz |
| --- | --- |
| `cargo run -p jambo-talk` | Abre o app |
| `bash testes/rodar.sh` | Estilo, avisos do compilador e os testes, sem tocar som nem abrir aparelho |
| `bash testes/rodar.sh --tudo` | Também as simulações de rede e de vídeo. Antes de um pacote |
| `cargo run -p jambo-ui --example vitrine` | Mostra as telas com gente de mentira |

## Licença

Todos os direitos reservados. O código não pode ser copiado, modificado nem distribuído sem
autorização por escrito do autor: veja [`LICENSE`](LICENSE).
