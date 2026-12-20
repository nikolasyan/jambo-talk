// Faz o papel do Rust em cada página: presença e sinais passam de uma pra outra
// por um BroadcastChannel, com as mesmas regras do `presence.rs`. O `rede` estraga
// a rede de propósito, e o `t` clica e mede.
(() => {
  const opcoes = new URLSearchParams(location.search);
  const id = opcoes.get("id");
  // Cinco vezes mais rápido que o de verdade (anúncio a cada 5 s, offline em 15).
  const ANUNCIO = Number(opcoes.get("anuncio") ?? 1000);
  const OFFLINE = Number(opcoes.get("offline") ?? 3000);
  const espera = (ms) => new Promise((r) => setTimeout(r, ms));
  localStorage.setItem(
    "jambo.settings",
    JSON.stringify({ noiseSuppression: false, animatedBackground: false, voiceMode: opcoes.get("voz") ?? "aberto" }),
  );

  const rede = (window.rede = {
    /** Chega alguma coisa do gossip. */
    chega: true,
    /** Chega presença (os sinais continuam). */
    presenca: true,
    /** Atraso da presença, em ms. */
    atrasoPresenca: 0,
    /** Cada sinal atrasa de 50 ms até isto a mais, então eles trocam de ordem. */
    bagunca: 0,
  });
  /** "ok", "falta" (não há nenhum), "trava" (nunca responde) ou "lento". */
  window.microfone = opcoes.get("microfone") ?? "ok";
  window.atrasoTecla = 0;
  window.teclas = [];
  window.avisos = [];
  window.conexoes = [];
  window.mics = [];
  /** O que aconteceu com o microfone e com os avisos, em ordem. */
  window.linha = [];

  const marcar = (o_que) => window.linha.push(o_que);

  const retornos = {};
  const ouvintes = {};
  let proximo = 1;
  const emitir = (event, payload) => (ouvintes[event] ?? []).forEach((h) => retornos[h]?.({ event, id: 1, payload }));

  const eu = (window.eu = { id, name: id, avatar: null, online: true, isMe: true, channel: null, mic: true, cam: false, screen: false });
  const livro = {};
  const lista = () => [
    { ...eu },
    ...Object.values(livro)
      .map((e) => ({ id: e.id, name: e.id, avatar: null, isMe: false, online: e.online, channel: null, mic: false, cam: false, screen: false, ...(e.online && e.p) }))
      .sort((a, b) => b.online - a.online || (a.name < b.name ? -1 : 1)),
  ];
  const mostrar = () => emitir("presence_updated", lista());

  const gossip = new BroadcastChannel("gossip");
  let seq = Date.now() * 1000;
  const mandar = (m) => gossip.postMessage({ de: id, seq: ++seq, ...m });
  const anunciar = () => mandar({ p: { channel: eu.channel, mic: eu.mic, cam: eu.cam, screen: eu.screen } });
  const presenca = (m) => {
    const e = (livro[m.de] ??= { id: m.de, online: false, p: {}, seq: 0 });
    if (m.seq <= e.seq) return;
    const mudou = !e.online || JSON.stringify(e.p) !== JSON.stringify(m.p);
    Object.assign(e, { online: true, p: m.p, seq: m.seq, em: performance.now() });
    if (mudou) mostrar();
  };
  gossip.onmessage = ({ data: m }) => {
    if (!rede.chega) return;
    if (m.p && rede.presenca) setTimeout(() => presenca(m), rede.atrasoPresenca);
    if (m.para === id) {
      const atraso = rede.bagunca ? 50 + Math.random() * rede.bagunca : 0;
      setTimeout(() => emitir("signal_received", { from: m.de, payload: m.payload }), atraso);
    }
  };
  setInterval(() => {
    anunciar();
    const sumiram = Object.values(livro).filter((e) => e.online && performance.now() - e.em > OFFLINE);
    for (const e of sumiram) Object.assign(e, { online: false, p: {}, seq: 0 });
    if (sumiram.length) mostrar();
  }, ANUNCIO);

  const perfil = () => ({ id, name: id, avatar: null, groupCode: "codigo-de-teste" });
  const mudar = (novo) => {
    Object.assign(eu, novo);
    anunciar();
    mostrar();
  };
  const comandos = {
    "plugin:event|listen": (a) => ((ouvintes[a.event] ??= []).push(a.handler), proximo++),
    "plugin:global-shortcut|register": async (a) => {
      await espera(window.atrasoTecla);
      if (a.shortcuts.some((s) => window.teclas.includes(s))) throw "tecla já registrada";
      window.teclas.push(...a.shortcuts);
    },
    "plugin:global-shortcut|unregister": (a) => void (window.teclas = window.teclas.filter((k) => !a.shortcuts.includes(k))),
    profile_get: perfil,
    profile_save: perfil,
    group_code_set: perfil,
    group_get: () => ({ name: "Teste", channels: [{ id: "geral", name: "Geral" }, { id: "outro", name: "Outro" }], stunServers: [] }),
    presence_get: lista,
    net_status_get: () => "connected",
    net_report_get: () => ({ status: "connected", relay: "ok", relayUrl: null, dht: "ok", dhtNodes: 5, clock: "ok", clockOffsetSecs: 0, neighbors: 1, reconnects: 0, retryInSecs: null, lastError: null }),
    channel_join: (a) => mudar({ channel: a.channel }),
    channel_leave: () => mudar({ channel: null, cam: false, screen: false }),
    media_state_set: mudar,
    signal_send: (a) => mandar({ para: a.to, payload: a.payload }),
    sound_play: async (a) => {
      await espera(600);
      window.avisos.push(a.which);
      marcar(`${a.which} ouvido`);
      return true;
    },
  };
  window.__TAURI_INTERNALS__ = {
    transformCallback: (f) => ((retornos[proximo] = f), proximo++),
    unregisterCallback() {},
    convertFileSrc: (x) => x,
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
    invoke: async (nome, a) => {
      if (nome !== "log_write") await espera(2);
      return (await comandos[nome]?.(a)) ?? null;
    },
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };

  // Espia as conexões e o microfone, sem mudar nada.
  const RPC = window.RTCPeerConnection;
  window.RTCPeerConnection = class extends RPC {
    constructor(...a) {
      super(...a);
      window.conexoes.push(this);
    }
  };
  const pedir = navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices);
  navigator.mediaDevices.getUserMedia = async (c) => {
    if (!c.audio) return pedir(c);
    marcar("pede");
    if (window.microfone === "falta") throw new DOMException("nenhum", "NotFoundError");
    if (window.microfone === "trava") await new Promise((r) => (window.destravar = r));
    if (window.microfone === "lento") await espera(1500);
    const stream = await pedir(c);
    window.mics.push(stream);
    marcar("abre");
    return stream;
  };
  const parar = MediaStreamTrack.prototype.stop;
  MediaStreamTrack.prototype.stop = function () {
    if (this.readyState === "live" && window.mics.some((s) => s.getTracks().includes(this))) marcar("fecha");
    return parar.call(this);
  };

  const botao = (texto) =>
    [...document.querySelectorAll("button")].find((b) => texto.test(`${b.ariaLabel ?? ""}|${b.title}|${b.textContent}`));
  const clicar = (texto) => {
    const b = botao(texto);
    b?.click();
    return !!b;
  };
  window.t = {
    pronto() {
      if (document.querySelector(".channel")) return true;
      clicar(/canais|continuar|entrar|pular/i);
      return false;
    },
    entrar: (i = 0) => document.querySelectorAll(".channel")[i].click(),
    sair: () => clicar(/\bsair\b/i),
    microfone: () => clicar(/^(ligar|desligar|sem) microfone/i),
    camera: () => clicar(/(ligar|desligar) câmera/i),
    noCanal: () => [...new Set([...document.querySelectorAll("[data-tile]")].map((q) => q.dataset.tile.split(":")[0]))].sort().join(),
    ligada: () => conexoes.at(-1)?.connectionState === "connected",
    fechada: () => conexoes.every((c) => c.connectionState === "closed"),
    micsAbertos: () => mics.flatMap((s) => s.getTracks()).filter((x) => x.readyState === "live").length,
    erro: () => [...document.querySelectorAll(".error")].map((e) => e.textContent).join(" "),
    desconectarMicrofone() {
      const trilha = mics.at(-1).getTracks()[0];
      parar.call(trilha);
      trilha.dispatchEvent(new Event("ended"));
    },
    /** Pacotes de voz que chegam em 1 s. */
    async pacotes() {
      const soma = async () => {
        let n = 0;
        for (const c of conexoes) {
          if (c.connectionState === "closed") continue;
          (await c.getStats()).forEach((s) => s.type === "inbound-rtp" && s.kind === "audio" && (n += s.packetsReceived));
        }
        return n;
      };
      const antes = await soma();
      await espera(1000);
      return (await soma()) - antes;
    },
    /** O som mais alto que chega do outro em 1,5 s, de 0 a 1. */
    async volume() {
      const trilha = conexoes.at(-1).getReceivers().find((r) => r.track.kind === "audio").track;
      const ctx = new AudioContext();
      const medidor = ctx.createAnalyser();
      ctx.createMediaStreamSource(new MediaStream([trilha])).connect(medidor);
      const som = new Float32Array(medidor.fftSize);
      let pico = 0;
      for (let i = 0; i < 75; i++) {
        await espera(20);
        medidor.getFloatTimeDomainData(som);
        for (const v of som) pico = Math.max(pico, Math.abs(v));
      }
      await ctx.close();
      return pico;
    },
  };
})();
