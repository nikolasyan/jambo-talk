// Serve o app pronto, abre o navegador (sempre mudo, com microfone e câmera
// falsos) e comanda as páginas pelo protocolo de depuração.
import { spawn } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";

const AQUI = import.meta.dirname ?? path.dirname(new URL(import.meta.url).pathname.replace(/^\/(\w:)/, "$1"));
const TIPOS = { ".js": "text/javascript", ".css": "text/css", ".html": "text/html", ".wasm": "application/wasm" };
const LUGARES = [
  process.env.NAVEGADOR,
  ...[process.env["ProgramFiles(x86)"], process.env.ProgramFiles, process.env.LOCALAPPDATA]
    .filter(Boolean)
    .flatMap((raiz) => [`${raiz}/Microsoft/Edge/Application/msedge.exe`, `${raiz}/Google/Chrome/Application/chrome.exe`]),
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  "/usr/bin/microsoft-edge",
  "/usr/bin/google-chrome",
  "/usr/bin/chromium",
];

/** A mesma regra de segurança do app de verdade: o que ela barra lá, falha aqui. */
const CSP = Object.entries(JSON.parse(fs.readFileSync(path.join(AQUI, "../../src-tauri/tauri.conf.json"), "utf8")).app.security.csp)
  .map(([regra, valor]) => `${regra} ${valor}`)
  .join("; ");

export const sono = (ms) => new Promise((r) => setTimeout(r, ms));

export async function abrir(dist, temporaria) {
  const exe = LUGARES.find((l) => l && fs.existsSync(l));
  if (!exe) throw new Error("Não achei Edge nem Chrome. Aponte o executável na variável NAVEGADOR.");

  const servidor = http.createServer((pedido, resposta) => {
    const url = pedido.url.split("?")[0];
    const arquivo = url === "/simulacao.js" ? path.join(AQUI, "simulacao.js") : path.join(dist, url === "/" ? "index.html" : url);
    if (!fs.existsSync(arquivo)) return resposta.writeHead(404).end();
    const corpo = fs.readFileSync(arquivo);
    resposta.setHeader("content-type", TIPOS[path.extname(arquivo)] ?? "application/octet-stream");
    resposta.setHeader("content-security-policy", CSP);
    resposta.end(url === "/" ? corpo.toString().replace("<head>", '<head><script src="/simulacao.js"></script>') : corpo);
  });
  await new Promise((r) => servidor.listen(0, "127.0.0.1", r));
  const base = `http://localhost:${servidor.address().port}`;

  const perfil = fs.mkdtempSync(path.join(temporaria, "perfil-"));
  const navegador = spawn(
    exe,
    [
      "--headless=new",
      "--mute-audio", // Nunca tirar: ninguém pode tomar susto com o teste.
      "--use-fake-ui-for-media-stream",
      "--use-fake-device-for-media-stream",
      "--autoplay-policy=no-user-gesture-required",
      "--disable-features=WebRtcHideLocalIpsWithMdns",
      "--disable-background-timer-throttling",
      "--disable-renderer-backgrounding",
      "--disable-backgrounding-occluded-windows",
      "--no-first-run",
      "--remote-debugging-port=0",
      `--user-data-dir=${perfil}`,
      "about:blank",
    ],
    { stdio: ["ignore", "ignore", "pipe"] },
  );
  const matar = () => navegador.kill();
  process.once("exit", matar);
  const porta = await new Promise((r, falha) => {
    navegador.once("error", falha);
    navegador.stderr.on("data", (d) => {
      const m = /127\.0\.0\.1:(\d+)/.exec(d);
      if (m) r(m[1]);
    });
  });

  const conexoes = [];
  /** Abre o app como uma pessoa do grupo. `opcoes` vai pra `simulacao.js`. */
  async function pessoa(id, opcoes = {}) {
    const url = `${base}/?${new URLSearchParams({ id, ...opcoes })}`;
    const aba = await (await fetch(`http://127.0.0.1:${porta}/json/new?${encodeURIComponent(url)}`, { method: "PUT" })).json();
    const ws = new WebSocket(aba.webSocketDebuggerUrl);
    await new Promise((r) => (ws.onopen = r));
    conexoes.push(ws);
    const espera = new Map();
    let n = 0;
    ws.onmessage = (m) => {
      const d = JSON.parse(m.data);
      espera.get(d.id)?.(d);
      espera.delete(d.id);
    };
    const pedir = (method, params = {}) =>
      new Promise((r) => {
        espera.set(++n, r);
        ws.send(JSON.stringify({ id: n, method, params }));
      });
    // A menor janela que o app aceita: é onde as coisas se atropelam.
    const [width, height] = (process.env.JANELA ?? "960x560").split("x").map(Number);
    await pedir("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false });
    const p = {
      id,
      /** Roda um trecho na página e devolve o valor. */
      async ve(expression) {
        const d = await pedir("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true, userGesture: true });
        if (d.result?.exceptionDetails) {
          throw new Error(`${id}: ${d.result.exceptionDetails.exception?.description ?? "erro na página"}`);
        }
        return d.result?.result?.value;
      },
      /** Espera a expressão valer `true`. Devolve quantos ms levou, ou `null`. */
      async ate(expressao, ms = 10_000) {
        const inicio = Date.now();
        while (Date.now() - inicio < ms) {
          if ((await p.ve(expressao).catch(() => null)) === true) return Date.now() - inicio;
          await sono(30);
        }
        return null;
      },
      /** Foto da página, só com `FOTOS=pasta`: pra conferir as telas no olho. */
      async foto(nome) {
        if (!process.env.FOTOS) return;
        fs.mkdirSync(process.env.FOTOS, { recursive: true });
        const d = await pedir("Page.captureScreenshot", { format: "png" });
        fs.writeFileSync(path.join(process.env.FOTOS, `${nome}-${id}.png`), Buffer.from(d.result.data, "base64"));
      },
      fechar: () => fetch(`http://127.0.0.1:${porta}/json/close/${aba.id}`),
      /** Como fechar o app pelo Gerenciador de Tarefas. */
      matar: () => void pedir("Page.crash"),
    };
    if ((await p.ate("typeof t === 'object' && t.pronto()", 15_000)) === null) throw new Error(`o app não abriu pra ${id}`);
    return p;
  }

  async function encerrar() {
    for (const ws of conexoes) ws.close();
    matar();
    process.off("exit", matar);
    servidor.close();
    await sono(1200);
    try {
      fs.rmSync(perfil, { recursive: true, force: true, maxRetries: 8, retryDelay: 300 });
    } catch (e) {
      // Com o PC ocupado o navegador demora a soltar os arquivos: não é falha do app.
      console.warn(`  (sobrou a pasta temporária ${perfil}: ${e.code})`);
    }
  }
  return { pessoa, encerrar };
}
