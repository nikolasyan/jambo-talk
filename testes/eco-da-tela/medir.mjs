/**
 * A voz da galera fica fora do som da tela? Prova com o app de verdade.
 *
 * ATENÇÃO: toca um tom baixo (2% do máximo) por uns 6 segundos. Avise quem está no PC.
 *
 *   pnpm tauri build --no-bundle
 *   cargo build -p jambo-media --example medir_tom
 *   node --experimental-websocket testes/eco-da-tela/medir.mjs
 *
 * O app toca o tom pelo mesmo caminho da voz e captura o som do PC como faz ao
 * compartilhar a tela inteira. Um programa de fora mede ao mesmo tempo: ele tem que ouvir o
 * tom, senão o teste não prova nada. Não entra em canal e não grava nada.
 */
import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const RAIZ = path.join(path.dirname(fileURLToPath(import.meta.url)), "../..");
const HZ = 523;
const SEGUNDOS = 4;
const PORTA = 9378;
const pasta = path.join(RAIZ, "target/teste-eco");
const sono = (ms) => new Promise((r) => setTimeout(r, ms));

fs.rmSync(pasta, { recursive: true, force: true });
const app = spawn(path.join(RAIZ, "target/release/jambo-talk.exe"), [], {
  env: {
    ...process.env,
    JAMBO_DATA_DIR: pasta,
    WEBVIEW2_USER_DATA_FOLDER: path.join(pasta, "webview"),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORTA}`,
  },
  stdio: "ignore",
});
const prazo = setTimeout(() => (app.kill(), console.log("passou do tempo"), process.exit(1)), 60_000);

/** Roda dentro da página do app. */
const NA_PAGINA = `(async () => {
  const { invoke, transformCallback } = window.__TAURI_INTERNALS__;
  const ctx = new AudioContext();
  const tom = new OscillatorNode(ctx, { frequency: ${HZ} });
  const volume = new GainNode(ctx, { gain: 0 });
  const saida = new MediaStreamAudioDestinationNode(ctx);
  tom.connect(volume).connect(saida);
  const alto = Object.assign(new Audio(), { srcObject: saida.stream });
  await alto.play();
  const pedacos = [];
  const canal = transformCallback((m) => m.end || pedacos.push(new Int16Array(m.message instanceof ArrayBuffer ? m.message : new Uint8Array(m.message).buffer)));
  const id = Date.now();
  await invoke("screen_sound_start", { id, window: null, sound: "__CHANNEL__:" + canal });
  tom.start();
  volume.gain.linearRampToValueAtTime(0.02, ctx.currentTime + 0.8);
  await new Promise((r) => setTimeout(r, 1200));
  pedacos.length = 0;
  window.tocando = true;
  await new Promise((r) => setTimeout(r, ${SEGUNDOS * 1000 + 300}));
  await invoke("screen_sound_stop", { id });
  volume.gain.setValueAtTime(0.02, ctx.currentTime);
  volume.gain.linearRampToValueAtTime(0, ctx.currentTime + 0.5);
  await new Promise((r) => setTimeout(r, 600));
  await ctx.close();
  let [re, im, n, pico] = [0, 0, 0, 0];
  for (const p of pedacos) for (let i = 0; i < p.length; i += 2, n++) {
    const v = p[i] / 32768, a = (2 * Math.PI * ${HZ} * n) / 48000;
    re += v * Math.cos(a); im += v * Math.sin(a); pico = Math.max(pico, Math.abs(v));
  }
  const db = (x) => Math.round(200 * Math.log10(Math.max(x, 1e-6))) / 10;
  return { segundos: n / 48000, tom: db((2 * Math.hypot(re, im)) / Math.max(n, 1)), pico: db(pico) };
})()`;

let certo = false;
try {
  let pagina;
  for (let i = 0; i < 60 && !pagina; i++) {
    await sono(300);
    pagina = await fetch(`http://127.0.0.1:${PORTA}/json`).then((r) => r.json()).then((l) => l.find((p) => p.type === "page")).catch(() => null);
  }
  const ws = new WebSocket(pagina.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let n = 0;
  const esperando = new Map();
  ws.onmessage = ({ data }) => {
    const m = JSON.parse(data);
    esperando.get(m.id)?.(m.result);
  };
  const ve = (expression) =>
    new Promise((r) => {
      esperando.set(++n, r);
      ws.send(JSON.stringify({ id: n, method: "Runtime.evaluate", params: { expression, awaitPromise: true, returnByValue: true, userGesture: true } }));
    });
  await sono(3000);
  const dentro = ve(NA_PAGINA);
  for (let i = 0; i < 50 && !(await ve("window.tocando === true")).result.value; i++) await sono(100);
  const fora = await new Promise((r) => {
    let texto = "";
    const p = spawn(path.join(RAIZ, "target/debug/examples/medir_tom.exe"), [String(HZ), String(SEGUNDOS - 0.5)]);
    p.stdout.on("data", (d) => (texto += d));
    p.on("close", () => r(Number(texto.trim().split(/\s+/).at(-1))));
  });
  const r = await dentro;
  if (r.exceptionDetails) throw new Error(JSON.stringify(r.exceptionDetails.exception));
  const { segundos, tom, pico } = r.result.value;
  console.log(`de fora do app, o tom chega a ${fora} dB`);
  console.log(`no som que iria com a tela, ${tom} dB (${segundos.toFixed(1)} s, pico geral ${pico} dB)`);
  if (!(fora > -60)) console.log("NÃO PROVA NADA: o tom não tocou, ou o Windows está no mudo.");
  else if (!(segundos > SEGUNDOS - 1)) console.log("NÃO PROVA NADA: a captura do app não trouxe som suficiente.");
  else certo = tom < fora - 40;
  console.log(certo ? "Certo: o som do app fica de fora." : "FALHA");
  ws.close();
} catch (e) {
  console.log("FALHA", e);
} finally {
  clearTimeout(prazo);
  app.kill();
}
await sono(1500);
fs.rmSync(pasta, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
process.exit(certo ? 0 : 1);
