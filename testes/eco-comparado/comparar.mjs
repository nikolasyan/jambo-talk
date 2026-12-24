/**
 * O nosso tira-eco contra o da v0.1.3, que é o do navegador. **Não toca som nenhum** e não
 * abre o microfone: o navegador recebe um arquivo no lugar dele, e uma saída de mentira. Antes
 * de cada caso, com silêncio total, o Windows diz se alguma saída de verdade abriu; se abriu,
 * o teste para ali.
 *
 *   pnpm tauri build --no-bundle      (na v0.1.3 ou na v0.2)
 *   cargo build -p jambo-media --example quem_toca
 *   node --experimental-websocket testes/eco-comparado/comparar.mjs
 *
 * O som do amigo toca direto pela página, pra servir de referência ao navegador. Num <audio>,
 * que é o caminho do app, ele reajusta a velocidade aos poucos, e o eco do arquivo não
 * acompanharia.
 */
import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const RAIZ = path.join(path.dirname(fileURLToPath(import.meta.url)), "../..");
const PASTA = path.join(RAIZ, "target/eco-comparado");
/** Quanto o som do amigo sai antes de o eco dele chegar no arquivo, além do que já há nele. */
const ANTES = Number(process.env.ANTES ?? 0.2);
const JUNTOS = Number(process.env.JUNTOS ?? 4);
const sono = (ms) => new Promise((r) => setTimeout(r, ms));

const nosso = (teste) =>
  execFileSync(
    "cargo",
    ["test", "--offline", "-q", "-p", "jambo-media", "--lib", `clean::tests::compared::${teste}`, "--", "--ignored", "--nocapture"],
    { cwd: RAIZ, env: { ...process.env, PROVA_ECO: PASTA }, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] },
  );

/** Os processos deste app que abriram uma saída de som de verdade. */
function saidasReais(pid) {
  const comando = "Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId | ConvertTo-Json -Compress";
  const todos = JSON.parse(execFileSync("powershell", ["-NoProfile", "-Command", comando], { encoding: "utf8", maxBuffer: 1e8 }));
  const nossos = new Set([pid]);
  for (let antes = 0; antes !== nossos.size; ) {
    antes = nossos.size;
    for (const p of todos) if (nossos.has(p.ParentProcessId)) nossos.add(p.ProcessId);
  }
  if (nossos.size < 3) throw new Error("não achei os processos do app");
  const alvo = process.env.CARGO_TARGET_DIR ?? "target";
  const linhas = execFileSync(path.join(RAIZ, alvo, "debug/examples/quem_toca.exe"), { encoding: "utf8" }).trim().split(/\r?\n/);
  return linhas.filter((l) => nossos.has(Number(l.split(" ")[0])));
}

/** Toca zeros por um tempo, pra saída que houver aparecer. */
const silencio = async () => {
  const ctx = new AudioContext();
  await ctx.resume();
  const saida = new MediaStreamAudioDestinationNode(ctx);
  const zeros = new AudioBufferSourceNode(ctx, { buffer: ctx.createBuffer(1, 48000, 48000), loop: true });
  zeros.connect(saida);
  zeros.start();
  window.alto = Object.assign(new Audio(), { srcObject: saida.stream });
  await window.alto.play();
  await new Promise((r) => setTimeout(r, 1000));
};

/** Roda dentro da página do app. `longe` é o som do amigo; vazio, ele não fala. */
const naPagina = async (longe, antes) => {
  const ctx = new AudioContext({ sampleRate: 48000 });
  await ctx.resume();
  const codigo = `registerProcessor("grava", class extends AudioWorkletProcessor {
    process([e]) { if (e[0]) this.port.postMessage([currentFrame, e[0].slice()]); return true; }
  })`;
  await ctx.audioWorklet.addModule(URL.createObjectURL(new Blob([codigo], { type: "text/javascript" })));
  const bruto = Uint8Array.from(atob(longe), (c) => c.charCodeAt(0));
  const amigo = bruto.length ? await ctx.decodeAudioData(bruto.buffer) : null;

  const mic = await navigator.mediaDevices.getUserMedia({
    audio: { echoCancellation: true, noiseSuppression: false, autoGainControl: false, channelCount: 1 },
  });
  const grava = new AudioWorkletNode(ctx, "grava");
  const pedacos = [];
  let apito = null;
  await new Promise((pronto) => {
    grava.port.onmessage = ({ data: [quadro, som] }) => {
      pedacos.push([quadro, som]);
      if (apito === null) {
        const i = som.findIndex((v) => Math.abs(v) > 0.1);
        if (i < 0) return;
        apito = quadro + i;
        // O apito está em 0,5 s do arquivo, e o som de verdade começa em 2 s.
        if (amigo) {
          const toca = new AudioBufferSourceNode(ctx, { buffer: amigo });
          toca.connect(ctx.destination);
          toca.start(apito / 48000 + 1.5 - antes);
        }
      } else if (quadro > apito + 48000 * 17.6) pronto();
    };
    new MediaStreamAudioSourceNode(ctx, { mediaStream: mic }).connect(grava);
  });
  const { echoCancellation, sampleRate } = mic.getAudioTracks()[0].getSettings();
  mic.getTracks().forEach((t) => t.stop());
  await ctx.close();
  const inicio = apito + 48000 * 1.5;
  const tudo = new Float32Array(48000 * 16);
  for (const [quadro, som] of pedacos)
    for (let i = 0; i < som.length; i++) {
      const j = quadro + i - inicio;
      if (j >= 0 && j < tudo.length) tudo[j] = som[i];
    }
  const bytes = new Uint8Array(tudo.buffer);
  let texto = "";
  for (let i = 0; i < bytes.length; i += 32768) texto += String.fromCharCode(...bytes.subarray(i, i + 32768));
  return { som: btoa(texto), echoCancellation, sampleRate, buracos: pedacos.filter(([q], i) => i && q - pedacos[i - 1][0] !== 128).length };
};

async function navegador(pedido, porta) {
  const [caso, antes = ANTES] = pedido.split("@");
  const pasta = path.join(PASTA, `perfil-${pedido}`);
  const arquivo = path.join(PASTA, `${caso}.wav`);
  const app = spawn(path.join(RAIZ, "target/release/jambo-talk.exe"), [], {
    env: {
      ...process.env,
      JAMBO_DATA_DIR: pasta,
      WEBVIEW2_USER_DATA_FOLDER: path.join(pasta, "webview"),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: [
        `--remote-debugging-port=${porta}`,
        // O `--mute-audio` calaria também a referência do eco. Este usa uma saída de mentira.
        "--disable-audio-output",
        "--use-fake-device-for-media-stream",
        "--use-fake-ui-for-media-stream",
        `--use-file-for-fake-audio-capture="${arquivo}%noloop"`,
        "--disable-background-timer-throttling",
        "--disable-renderer-backgrounding",
      ].join(" "),
    },
    stdio: "ignore",
  });
  const prazo = setTimeout(() => app.kill(), 50_000);
  try {
    let pagina;
    for (let i = 0; i < 60 && !pagina; i++) {
      await sono(300);
      pagina = await fetch(`http://127.0.0.1:${porta}/json`).then((r) => r.json()).then((l) => l.find((p) => p.type === "page")).catch(() => null);
    }
    const ws = new WebSocket(pagina.webSocketDebuggerUrl);
    await new Promise((r) => (ws.onopen = r));
    // A página do app só aceita código dela: pra gravar aqui dentro, esta janela abre exceção.
    for (const [id, method, params] of [[2, "Page.setBypassCSP", { enabled: true }], [3, "Page.reload", {}]]) {
      ws.send(JSON.stringify({ id, method, params }));
      await sono(300);
    }
    await sono(2500);
    const longe = caso.startsWith("so-eu") ? "" : fs.readFileSync(path.join(PASTA, `longe-${caso.at(-1)}.wav`)).toString("base64");
    let id = 10;
    const ve = (expression) =>
      new Promise((r, falha) => {
        const meu = ++id;
        ws.onmessage = ({ data }) => {
          const m = JSON.parse(data);
          if (m.id === meu) r(m.result);
        };
        ws.onclose = () => falha(new Error("o app fechou"));
        ws.send(JSON.stringify({ id: meu, method: "Runtime.evaluate", params: { expression, awaitPromise: true, returnByValue: true, userGesture: true } }));
      });
    await ve(`(${silencio})()`);
    if (!(await ve("window.alto.currentTime > 0.5")).result.value) throw new Error("o silêncio não tocou: não dá pra garantir nada");
    const reais = saidasReais(app.pid);
    if (reais.length) throw new Error(`há saída de som de verdade (${reais}): parei antes de tocar`);
    const resposta = await ve(`(${naPagina})(${JSON.stringify(longe)}, ${antes})`);
    if (resposta.exceptionDetails) throw new Error(JSON.stringify(resposta.exceptionDetails.exception));
    const { som, ...dados } = resposta.result.value;
    fs.writeFileSync(path.join(PASTA, `${pedido}.f32`), Buffer.from(som, "base64"));
    console.log(pedido, JSON.stringify(dados));
  } finally {
    clearTimeout(prazo);
    app.kill();
  }
}

fs.mkdirSync(PASTA, { recursive: true });
nosso("escreve_os_sons");
const casos = process.argv[2]?.split(",") ?? fs.readdirSync(PASTA).filter((f) => f.endsWith(".wav") && !f.startsWith("longe")).map((f) => f.slice(0, -4));
for (let i = 0; i < casos.length; i += JUNTOS) await Promise.all(casos.slice(i, i + JUNTOS).map((c, j) => navegador(c, 9400 + i + j)));
if (!process.argv[2]) console.log(nosso("compara"));
await sono(1000);
for (const f of fs.readdirSync(PASTA)) if (f.startsWith("perfil-")) fs.rmSync(path.join(PASTA, f), { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
process.exit(0);
