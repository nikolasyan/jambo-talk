// pnpm test:ponta [cenários]   — sem nomes, roda todos.
import fs from "node:fs";
import path from "node:path";
import { build } from "vite";

import { abrir, sono } from "./navegador.mjs";

const TEMPORARIA = path.resolve("node_modules/.cache/ponta-a-ponta");
/** Uma por execução, pra dar pra rodar cenários ao mesmo tempo em terminais separados. */
const DIST = path.join(TEMPORARIA, `dist-${process.pid}`);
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

  async borda(app) {
    const [a, b] = await dupla(app, PAPEIS[0], { voz: "apertar", microfone: "silencio" });
    confere(!(await a.ve("t.borda('aaaa')")) && !(await b.ve("t.borda('aaaa')")), "tecla solta: tudo apagado");
    await a.ve("tecla(true)");
    const minha = await a.ate("t.borda('aaaa')", 1000);
    const dele = await b.ate("t.borda('aaaa')", 1000);
    confere(minha !== null && dele !== null, "tecla apertada, sem som nenhum: acende nos dois", `${minha} e ${dele} ms`);
    await sono(9000);
    confere((await a.ve("t.borda('aaaa')")) && (await b.ve("t.borda('aaaa')")), "e segue acesa enquanto segura");
    await b.foto("borda");
    await a.ve("tecla(false)");
    confere((await a.ate("!t.borda('aaaa')", 1000)) !== null && (await b.ate("!t.borda('aaaa')", 1000)) !== null, "soltou: apaga nos dois");
  },

  async plateia(app) {
    const [a, b] = await dupla(app);
    const c = await app.pessoa("mmmm");
    await c.ve("t.entrar()");
    await c.ate("conexoes.length === 2 && conexoes.every((x) => x.connectionState === 'connected')", 15_000);
    await a.ve("t.tela()");
    const ve = (p) => p.ate("t.plateia('aaaa').includes('zzzz') || t.plateia('aaaa').includes('você')", 8000);
    confere((await ve(a)) !== null && (await ve(b)) !== null, "quem recebe a tela aparece", await a.ve("t.plateia('aaaa')"));
    confere((await b.ate("t.plateia('aaaa').includes('mmmm')", 8000)) !== null, "e um espectador vê o outro", await b.ve("t.plateia('aaaa')"));
    await sono(4000);
    confere(!(await a.ve("toques.join()")).includes("plateia"), "quem já estava no canal não faz som", await a.ve("toques.join()"));
    await b.foto("plateia");
    await a.foto("plateia");
    confere((await b.ve("t.saidas().length")) === 6, "a voz de dois e o som da tela tocam em separado", await b.ve("t.saidas().length"));
    const normal = await b.ve("t.somDaTela()");
    const mexeu = await b.ve("t.volumeDaTela('aaaa', 400)");
    await sono(300);
    const alto = await b.ve("t.somDaTela()");
    confere(mexeu && alto > normal * 3.2 && normal > 0.02, "a barra de volume da tela está à vista e vai a 400%", `${normal.toFixed(3)} → ${alto.toFixed(3)}`);
    await b.foto("volume");
    await b.ve("document.querySelector('[data-tile=\"aaaa:screen\"] .tile').click()");
    await sono(500);
    const coberto = await b.ve(`(() => {
      const barra = document.querySelector("[data-tile='aaaa:screen'] input[type=range]");
      const r = barra.getBoundingClientRect();
      return [0.05, 0.5, 0.95].some((x) => document.elementFromPoint(r.x + r.width * x, r.y + r.height / 2) !== barra);
    })()`);
    confere(coberto === false, "no modo expandido, nada cobre a barra de volume");
    await b.foto("expandido");
    await b.ve("document.querySelector('[data-tile=\"aaaa:screen\"] .tile').click()");
    await c.ve("t.sair()");
    confere((await a.ate("!t.plateia('aaaa').includes('mmmm')", 8000)) !== null, "saiu do canal: some da plateia");
    await a.ve("t.tela()");
    await sono(1500);
    for (const [tela, texto] of [["eco", /eco/], ["sem", /opção de áudio/]]) {
      await a.ve(`tela = "${tela}"; t.tela()`);
      await a.ate("!!document.querySelector('.note')", 5000);
      const nota = await a.ve("document.querySelector('.note')?.textContent.trim() ?? ''");
      confere(texto.test(nota), `tela "${tela}": avisa o motivo`, nota);
      await a.foto(`aviso-${tela}`);
      confere((await b.ate("!!document.querySelector('.no-sound')?.checkVisibility({ visibilityProperty: true })", 8000)) !== null, "e quem assiste vê que ela está sem som");
      await b.foto(`sem-som-${tela}`);
      await a.ve("t.tela()");
      await sono(1000);
    }
  },

  async somdatela(app) {
    const [a, b] = await dupla(app);
    const ligadas = "capturas.filter((c) => c.ligada).length";
    const perto = (hz, nota) => Math.abs(hz - nota) < 20;
    const compartilha = async () => {
      await a.ve("t.tela()");
      await b.ate("t.plateia('aaaa').includes('você')", 8000);
      await sono(1500);
      return [await b.ve("t.notaDaTela()"), await b.ve("t.somDaTela()")];
    };
    let [nota, alto] = await compartilha();
    confere(perto(nota, 880) && alto > 0.03 && alto < 0.08, "o outro ouve o som que o Rust capturou", `${nota} Hz, ${alto.toFixed(3)}`);
    confere((await a.ve(ligadas)) === 1 && (await a.ve("capturas[0].janela")) === null, "da tela inteira, com uma captura só");
    await a.ve("t.tela()");
    confere((await a.ate(`${ligadas} === 0`, 2000)) !== null, "parar a tela encerra a captura");
    await sono(1000);
    await a.ve("somDoRust = false");
    [nota, alto] = await compartilha();
    confere(perto(nota, 440) && alto > 0.03, "o Rust não conseguiu: vai o som do navegador", `${nota} Hz, ${alto.toFixed(3)}`);
    await a.ve("t.tela()");
    await sono(1000);
    await a.ve("somDoRust = true; t.tela()");
    await a.ate(`${ligadas} === 1`, 5000);
    await a.ve("t.sair()");
    confere((await a.ate(`${ligadas} === 0`, 2000)) !== null && (await a.ve("capturas.length")) === 2, "sair do canal também encerra");
  },

  async avisos(app) {
    const a = await app.pessoa("aaaa");
    const avisos = "[...document.querySelectorAll('.alert strong')].map((e) => e.textContent).join(' | ')";
    const fechar = "document.querySelectorAll('.alert .close').forEach((b) => b.click())";
    const espera = (texto) => a.ate(`(${avisos}).includes(${JSON.stringify(texto)})`, 4000);
    await a.ve("problemas.push('crashed'); avisar('problem', null)");
    confere((await espera("fechou sozinho")) !== null, "o que o Rust percebeu aparece", await a.ve(avisos));
    await a.ve("[...document.querySelectorAll('.alert button')].find((b) => /Exportar/.test(b.textContent)).click()");
    confere((await a.ate("/na pasta Downloads/.test(document.querySelector('.alert').textContent)", 3000)) !== null, "e o diagnóstico sai dali mesmo");
    await a.foto("aviso-queda");
    await a.ve(fechar);
    await a.ve("setTimeout(() => { throw new Error('teste'); }, 0)");
    confere((await espera("Algo deu errado no app")) !== null, "erro que ninguém tratou aparece");
    await a.ve(fechar);
    await a.ve("t.entrar()");
    await a.ate("!!document.querySelector('[data-tile]')", 8000);
    await a.ve("semRede = true; t.microfone()");
    confere((await espera("ligou ou desligou")) !== null, "o canal não soube do mudo: aparece");
    await a.foto("aviso-chamada");
    await a.ve("document.querySelector('[aria-label=Ajustes]').click()");
    await sono(500);
    const clicavel = await a.ve(`(() => {
      const x = document.querySelector("dialog .alert .close");
      const r = x?.getBoundingClientRect();
      return !!x && x.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
    })()`);
    confere(clicavel, "e dá pra fechar com os Ajustes abertos");
    await a.foto("aviso-ajustes");
    await a.ve("document.querySelector('dialog .alert .close').click(); semRede = false");
    await a.ve("document.querySelector('dialog [aria-label=Fechar]').click()");
    await a.ve("t.tela()");
    await a.ate("capturas.some((c) => c.ligada)", 5000);
    await sono(500);
    await a.ve("capturas.at(-1).cair()");
    confere((await a.ate("/som da sua tela parou/.test(document.querySelector('.note')?.textContent)", 3000)) !== null, "o som da tela caiu: diz como voltar");
    await a.foto("aviso-som-caiu");
  },

  async numeros(app) {
    const [a, b] = await dupla(app);
    await a.ve("t.tela()");
    await b.ate("t.plateia('aaaa').includes('você')", 8000);
    const clica = (texto) =>
      b.ve(`[...document.querySelectorAll("button")].find((x) => x.textContent.trim() === "${texto}" || x.title === "${texto}" || x.ariaLabel === "${texto}")?.click()`);
    const painel = "document.querySelector('dialog[open]')?.innerText ?? ''";
    await clica("Conexões");
    await b.ate(`/Conexão boa/.test(${painel})`, 5000);
    confere(!/dB/.test(await b.ve(painel)), "Conexões abre sem os números");
    await clica("Ver números");
    const pronto = await b.ate(`/Som da tela\\s+volume de/.test(${painel}) && /Tela que chega\\s+\\d+ ×/.test(${painel})`, 10_000);
    confere(pronto !== null, "e mostra a tela e o som que chegam", (await b.ve(painel)).replace(/\s+/g, " "));
    const db = async () => Number((await b.ve(painel)).match(/Som da tela\s+volume de (-?\d+)/)?.[1]);
    const antes = await db();
    await b.foto("numeros");
    await b.ve("t.volumeDaTela('aaaa', 400)");
    await sono(4500);
    const depois = await db();
    confere(Math.abs(antes - depois) <= 1, "o volume é o que chega, sem contar a barra daqui", `${antes} → ${depois} dB`);
    const cabe = await b.ve("(() => { const d = document.querySelector('dialog[open] .panel'); return d.scrollWidth <= d.clientWidth && d.getBoundingClientRect().bottom <= innerHeight; })()");
    confere(cabe, "cabe na menor janela");
    await clica("Esconder números");
    confere((await b.ate(`!/dB/.test(${painel})`, 2000)) !== null, "e esconde de novo");
  },

  async registro(app) {
    const [a, b] = await dupla(app);
    await a.ve("t.tela()");
    const tem = (lado) => `registro.some((l) => l.pessoas.some((p) => p.${lado}.length))`;
    // Uma linha a cada 10 s, e o vídeo só entra na segunda em que aparece.
    const [recebe, manda] = await Promise.all([b.ate(tem("in"), 32_000), a.ate(tem("out"), 32_000)]);
    const linha = await b.ve("JSON.stringify(registro.at(-1))");
    confere(recebe !== null && manda !== null, "os números do vídeo entram dos dois lados", linha);
    confere(!/\d+\.\d+\.\d+\.\d+|aaaa-|"name"/.test(linha), "sem IP nem nome");
  },

  async aparelhos(app) {
    const [a, b] = await dupla(app);
    const saida = await a.ve("t.escolher('Saída de som', 2)");
    confere(!!saida && (await a.ve("t.saidas()")).every((s) => s === saida), "outra saída: a voz e o elemento do cancelamento de eco vão juntos", JSON.stringify(await a.ve("t.saidas()")));
    await a.foto("ajustes");
    const antes = await a.ve("t.trilhas()");
    const mic = await a.ve("t.escolher('Microfone', 2)");
    confere(!!mic && (await a.ve("t.trilhas()")) === mic && mic !== antes, "outro microfone no meio da chamada");
    confere((await b.ve("t.volume()")) > 0.05 && (await a.ve("conexoes.length")) === 1, "o outro ouve o novo, na mesma conexão");
    confere((await a.ve("t.micsAbertos()")) === 1, "e o antigo fechou");
    await a.ve("t.escolher('Saída de som', 0)");
    confere((await a.ve("t.saidas()")).every((s) => s === ""), "de volta à saída padrão");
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
fs.rmSync(DIST, { recursive: true, force: true });
console.log(falhas ? `${falhas} falha(s)` : "Tudo certo.");
process.exit(falhas ? 1 : 0);
