// pnpm test:ponta [cenários]   — sem nomes, roda todos.
import fs from "node:fs";
import path from "node:path";
import { build } from "vite";

import { abrir, sono } from "./navegador.mjs";

const TEMPORARIA = path.resolve("node_modules/.cache/ponta-a-ponta");
const DIST = path.join(TEMPORARIA, "dist");
/** Quem tem o id menor manda recomeçar; o outro obedece. Os dois lados contam. */
const PAPEIS = [["aaaa", "zzzz"], ["zzzz", "aaaa"]];

let falhas = 0;
const confere = (certo, o_que, detalhe = "") => {
  if (!certo) falhas += 1;
  console.log(`  ${certo ? "ok   " : "FALHA"} ${o_que}${detalhe === "" ? "" : ` — ${detalhe}`}`);
};

/** Duas pessoas já conversando. */
async function dupla(app, [x, y] = PAPEIS[0], opcoes = {}) {
  const a = await app.pessoa(x, opcoes);
  const b = await app.pessoa(y, opcoes);
  await a.ve("t.entrar()");
  await b.ve("t.entrar()");
  if ((await a.ate("t.ligada()", 15_000)) === null) throw new Error("a dupla não ligou");
  await a.ate("t.micsAbertos() === 1");
  await b.ate("t.micsAbertos() === 1");
  await sono(800);
  return [a, b];
}

const CENARIOS = {
  async presenca(app) {
    const [a, b] = await dupla(app);
    const avisos = await a.ve("avisos.join()");
    await b.ve("t.camera()");
    await a.ate("!!document.querySelector('[data-tile] video')");
    await a.ve("rede.chega = false");
    await sono(5000);
    confere((await a.ve("t.ligada()")) && (await a.ve("t.pacotes()")) > 40, "gossip caído: a voz segue");
    confere((await a.ve("t.noCanal()")) === "aaaa,zzzz", "e a pessoa continua aparecendo");
    await b.ve("t.camera()");
    confere((await a.ate("!document.querySelector('[data-tile] video')", 9000)) !== null, "câmera desligada na queda: some pelo que chega");
    await a.ve("rede.chega = true");
    await sono(2500);
    confere((await a.ve("conexoes.length")) === 1 && (await a.ve("avisos.join()")) === avisos, "gossip volta: mesma conexão, sem aviso");
    await a.ve("rede.chega = false");
    await sono(4500);
    await b.ve("t.sair()");
    const ms = await a.ate("t.fechada()", 20_000);
    await sono(2500);
    confere(ms !== null && (await a.ve("t.noCanal()")) === "aaaa", "sair durante a queda: some", `${ms} ms`);
    confere((await a.ve("avisos.join()")) === `${avisos},saiu`, "com um aviso só");
  },

  async canal(app) {
    const [a, b] = await dupla(app);
    await b.ve("t.entrar(1)");
    const ms = await a.ate("t.fechada()");
    confere(ms !== null && ms < 1000, "foi pra outro canal: fecha na hora", `${ms} ms`);
    const antes = await a.ve("conexoes.length");
    await b.ve(`(async () => {
      const pc = new RTCPeerConnection();
      pc.addTrack(mics.at(-1).getTracks()[0]);
      await pc.setLocalDescription();
      __TAURI_INTERNALS__.invoke("signal_send", { to: "aaaa", payload: JSON.stringify({ description: pc.localDescription.toJSON() }) });
    })()`);
    await sono(1500);
    confere((await a.ve("conexoes.length")) === antes, "oferta de quem está em outro canal não abre voz");
  },

  async antes(app) {
    for (const papel of PAPEIS) {
      const [a, b] = await dupla(app, papel);
      await a.ve("t.sair()");
      await b.ve("t.sair()");
      await sono(2000);
      await a.ve("t.entrar()");
      await sono(1200);
      await a.ve("rede.atrasoPresenca = 700");
      await b.ve("t.entrar()");
      const ms = await a.ate("t.ligada()");
      confere(ms !== null && ms < 2500, `${a.id}: sinal 700 ms antes da presença`, `ligou em ${ms} ms`);
      await a.fechar();
      await b.fechar();
    }
  },

  async volta(app) {
    const vezes = Number(process.env.VEZES ?? 6);
    for (const papel of PAPEIS) {
      const [a, b] = await dupla(app, papel);
      for (const p of [a, b]) await p.ve("rede.bagunca = 500");
      const tempos = [];
      for (let i = 0; i < vezes; i++) {
        await a.ve("rede.presenca = false");
        await b.ve("t.sair()");
        await sono(300);
        await b.ve("t.entrar()");
        const inicio = Date.now();
        await sono(250);
        await a.ve("rede.presenca = true");
        await b.ate("t.ligada()", 20_000);
        tempos.push(Date.now() - inicio);
        await sono(1500);
        if (!(await b.ve("t.ligada()"))) tempos[i] = Infinity; // Ligou e caiu.
      }
      confere(Math.max(...tempos) < 3000, `${a.id}: o outro sai e volta sem eu ver, com a rede fora de ordem`, `${tempos.join(", ")} ms`);
      await a.fechar();
      await b.fechar();
    }
  },

  async morre(app) {
    // Aqui nos tempos de verdade: é a soma deles que importa.
    const [a, b] = await dupla(app, PAPEIS[0], { anuncio: 5000, offline: 15_000 });
    b.matar();
    const ms = await a.ate("t.fechada()", 35_000);
    confere(ms !== null && ms < 22_000, "o app do outro morreu: some", `${ms} ms`);
  },

  async microfone(app) {
    const [a, b] = await dupla(app);
    /** O que aconteceu desde a última vez, com os avisos e o microfone. */
    const linha = async () => (await a.ve("linha.splice(0)")).join(" > ");
    await linha();
    await a.ve("t.sair()");
    confere((await a.ate("eu.channel === null && t.fechada()", 400)) !== null, "sair: fora da chamada na hora");
    await a.ate("t.micsAbertos() === 0");
    let l = await linha();
    confere(l === "saiu ouvido > fecha", "e o microfone fecha depois do aviso", l);
    await a.ve("t.entrar()");
    await a.ate("t.micsAbertos() === 1");
    l = await linha();
    confere(l === "entrou ouvido > pede > abre", "entrar: o aviso acaba antes de o microfone abrir", l);
    await b.ve("t.sair()");
    await a.ate("linha.length > 0");
    l = await linha();
    confere(l === "saiu ouvido", "o aviso dos outros não mexe no microfone", l);
    await b.ve("t.entrar()");
    await a.ate("t.ligada()");
    await sono(1500);
    await linha();
    await a.ve("t.sair()");
    await sono(300);
    await a.ve("t.entrar()");
    await sono(2000);
    await a.ve("t.entrar(1)");
    await sono(2000);
    l = await linha();
    confere(!/pede|fecha/.test(l) && (await a.ve("t.micsAbertos()")) === 1, "voltar logo e trocar de canal aproveitam o aberto", l);
    await a.ve("t.entrar(0)");
    await a.ate("t.ligada()");
    await sono(800);
    const alto = await b.ve("t.volume()");
    await a.ve("t.microfone()");
    await sono(300);
    const mudo = await b.ve("t.volume()");
    confere(alto > 0.05 && mudo < 0.001, "o mudo cala de verdade", `${alto.toFixed(3)} → ${mudo.toFixed(5)}`);
    await a.ve("microfone = 'lento'");
    for (const ms of [0, 300, 900, 1700]) {
      await a.ve("t.sair()");
      await a.ate("t.micsAbertos() === 0");
      await a.ve("t.entrar()");
      await a.ate("eu.channel === 'geral'");
      await sono(ms);
      await a.ve("t.sair()");
      await sono(3500);
      confere((await a.ve("t.micsAbertos()")) === 0, `entrar e sair em ${ms} ms não deixa microfone aberto`);
    }
  },

  async semmicrofone(app) {
    const b = await app.pessoa("zzzz");
    const a = await app.pessoa("aaaa", { microfone: "falta" });
    await b.ve("t.entrar()");
    await a.ve("t.entrar()");
    await a.ate("t.ligada()");
    await a.ate("/só ouvindo/.test(t.erro())");
    confere((await a.ve("t.pacotes()")) > 40 && !(await a.ve("eu.mic")), "sem microfone: entra, ouve e aparece mudo");
    await a.ve("microfone = 'ok'; t.microfone()");
    await a.ate("eu.mic");
    const depois = await b.ve("t.volume()");
    confere(depois > 0.05 && (await a.ve("conexoes.length")) === 1, "o botão liga sem refazer a conexão", depois.toFixed(3));
    await a.ve("t.desconectarMicrofone()");
    await a.ate("t.micsAbertos() === 1");
    await sono(300);
    const mudo = await b.ve("t.volume()");
    confere(mudo < 0.001 && !(await a.ve("eu.mic")), "desconectado: outro abre, mas no mudo", await a.ve("t.erro()"));
    await a.ve("t.microfone()");
    await sono(300);
    confere((await b.ve("t.volume()")) > 0.05 && (await a.ve("eu.mic")), "e um clique solta");
  },

  async trava(app) {
    const a = await app.pessoa("aaaa", { microfone: "trava" });
    await a.ve("t.entrar()");
    const ms = await a.ate("/não respondeu/.test(t.erro())", 15_000);
    confere(ms !== null, "microfone que nunca responde: avisa e segue no canal", `${ms} ms`);
    await a.ve("destravar()");
    await sono(600);
    confere((await a.ve("t.micsAbertos()")) === 1 && !(await a.ve("eu.mic")), "respondeu tarde: entra no mudo");
    await a.ve("t.sair()");
    await a.ate("t.micsAbertos() === 0");
    await a.ve("t.entrar()");
    await sono(2000);
    await a.ve("t.sair()");
    await sono(2000);
    await a.ve("destravar()");
    await sono(500);
    confere((await a.ve("t.micsAbertos()")) === 0, "saiu com o pedido pendente: o que chega é fechado");
  },

  async tecla(app) {
    const a = await app.pessoa("aaaa", { voz: "apertar" });
    await a.ve("atrasoTecla = 600; t.entrar()");
    await a.ate("eu.channel === 'geral'");
    await a.ve("t.sair()");
    await sono(2000);
    confere((await a.ve("teclas.length")) === 0, "sair com a tecla ainda sendo registrada solta ela");
    await a.ve("t.entrar()");
    await sono(2500);
    confere((await a.ve("teclas.join()")) === "F8" && (await a.ve("t.erro()")) === "", "e na volta registra de novo");
  },
};

const pedidos = process.argv.slice(2);
const nomes = pedidos.length ? pedidos : Object.keys(CENARIOS);
const estranho = nomes.find((n) => !CENARIOS[n]);
if (estranho) {
  console.error(`Não existe o cenário "${estranho}". Tem: ${Object.keys(CENARIOS).join(", ")}.`);
  process.exit(2);
}
fs.mkdirSync(TEMPORARIA, { recursive: true });
await build({ logLevel: "warn", build: { outDir: DIST, emptyOutDir: true } });
for (const nome of nomes) {
  console.log(nome);
  const app = await abrir(DIST, TEMPORARIA);
  try {
    await CENARIOS[nome](app);
  } catch (e) {
    confere(false, "o cenário parou no meio", e.message);
  } finally {
    await app.encerrar();
  }
}
console.log(falhas ? `${falhas} falha(s)` : "Tudo certo.");
process.exit(falhas ? 1 : 0);
