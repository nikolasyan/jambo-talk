/**
 * A chamada com tudo em volta de mentira (Rust, malha, microfone e som), pra
 * conferir a ordem das coisas: o que acontece se algo demora, falha ou cruza.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { alerts } from "../alerts.svelte";
import type { MemberView } from "../api";

const fake = vi.hoisted(() => {
  const store = new Map<string, string>();
  Object.assign(globalThis, {
    window: globalThis,
    localStorage: { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => store.set(k, v) },
  });
  if (!globalThis.navigator) Object.assign(globalThis, { navigator: { onLine: true } });
  return {
    /** Tudo o que aconteceu, em ordem. */
    log: [] as string[],
    /** Quanto cada coisa demora, em ms. `Infinity` nunca responde. */
    ms: { join: 1, mic: 10, chime: 700, ptt: 1 } as Record<string, number>,
    fail: {} as Record<string, unknown>,
    /** Com quem a voz está de pé. */
    voice: new Set<string>(),
    /** Microfones de verdade abertos agora. */
    open: 0,
    /** O microfone da chamada: a trilha que vai pras conexões. */
    mic: null as null | { lose: () => void; enabled: boolean; isOpen: boolean },
    /** Câmeras e telas abertas. */
    captures: 0,
    /** A tecla do apertar pra falar. */
    press: null as null | ((down: boolean) => void),
    /** O que a malha conta de mim pros outros, e por onde chega o dos outros. */
    pulse: { talking: false, viewing: [] as string[] },
    hooks: null as null | { onPulse: (id: string, p: { talking: boolean; viewing: string[] }) => void },
    /** Os sons de interação, e a tela que o seletor devolve. */
    touches: [] as string[],
    silence: null as string | null,
    /** A tela vem com som, e as trilhas da última captura. */
    sound: false,
    tracks: [] as { drop: () => void }[],
    lines: [] as { o: string }[],
    /** Que vídeos a malha diz que chegam. */
    video: { cam: false, screen: false },
    keys: new Set<string>(),
    step: async (what: string) => {
      const ms = fake.ms[what] ?? 1;
      await new Promise((done) => ms !== Infinity && setTimeout(done, ms));
      if (fake.fail[what]) throw fake.fail[what];
    },
  };
});

vi.mock("../api", () => ({
  commands: {
    channelJoin: async (id: string) => {
      fake.log.push(`rust entra ${id}`);
      await fake.step("join");
    },
    channelLeave: async () => void fake.log.push("rust sai"),
    mediaStateSet: async (mic: boolean) => {
      fake.log.push(`mic ${mic}`);
      if (fake.fail.media) throw fake.fail.media;
    },
    signalSend: async () => {},
    metricsWrite: async (line: { o: string }) => void fake.lines.push(line),
  },
  shortcut: {
    hold: async (key: string, onChange: (down: boolean) => void) => {
      await fake.step("ptt");
      if (fake.keys.has(key)) throw new Error("já registrada");
      fake.keys.add(key);
      fake.press = onChange;
      return async () => void fake.keys.delete(key);
    },
  },
}));
vi.mock("../rtc/speaker", () => ({
  CHIME_WAIT_MS: 5000,
  checkSpeaker: async () => {},
  playTouch: async (_: unknown, which: string) => void fake.touches.push(which),
  playChannelSound: async (_: unknown, which: string) => {
    fake.log.push(`toca ${which}`);
    await fake.step("chime");
    fake.log.push(`tocou ${which}`);
  },
}));
vi.mock("../rtc/speaking", () => ({ SpeakingMeter: class { watch() {} unwatch() {} clear() {} } }));
vi.mock("./jambos.svelte", () => ({ jambos: { clear() {}, receive() {}, onHit: null } }));
vi.mock("../rtc/mesh", () => ({
  Mesh: class {
    ids: string[] = [];
    constructor(_: string, __: unknown, ___: unknown, private hooks: { onClosed: (id: string) => void }) {
      fake.hooks = hooks as unknown as typeof fake.hooks;
      fake.pulse = { talking: false, viewing: [] };
    }
    reconcile(ids: string[]) {
      for (const id of this.ids) if (!ids.includes(id)) this.hooks.onClosed(id);
      if (ids.join() !== this.ids.join()) fake.log.push(`malha [${ids}]`);
      this.ids = ids;
    }
    voiceUp = (id: string) => fake.voice.has(id);
    videoArriving = async () => ({ ...fake.video });
    setVideo() {}
    setVideoBitrate() {}
    syncWants() {}
    setPulse = (change: object) => void Object.assign(fake.pulse, change);
    numbers = async () => ({});
    closeAll() {
      fake.log.push("malha fecha");
    }
  },
}));
vi.mock("../rtc/media", async (original) => {
  const capture = async (sound = false) => {
    fake.captures += 1;
    const track = (counts: boolean) => {
      const ended: (() => void)[] = [];
      return {
        live: true,
        get readyState() {
          return this.live ? "live" : "ended";
        },
        stop() {
          if (this.live && counts) fake.captures -= 1;
          this.live = false;
        },
        addEventListener: (_: string, run: () => void) => void ended.push(run),
        /** Some sozinha, como um aparelho desconectado. */
        drop() {
          this.stop();
          ended.forEach((run) => run());
        },
      };
    };
    const video = track(true);
    const audio = sound ? [track(false)] : [];
    fake.tracks = [video, ...audio];
    return {
      getTracks: () => [video, ...audio],
      getVideoTracks: () => [video],
      getAudioTracks: () => audio,
      removeTrack: () => audio.pop(),
    };
  };
  return { ...(await original<object>()), getCamera: async () => { if (fake.fail.camera) throw fake.fail.camera; return capture(); }, getScreen: async () => { if (fake.fail.screen) throw fake.fail.screen; return { stream: await capture(fake.sound), silence: fake.silence }; } };
});
vi.mock("../rtc/audio", () => ({
  MicPipeline: class {
    stream = {};
    asked: string | null = null;
    using: string | null = null;
    onLost: ((label: string) => void) | null = null;
    /** Como uma trilha nasce: ligada. Quem quiser mudo tem que calar. */
    enabled = true;
    private raw: string | null = null;
    private turn = 0;
    static silent() {
      return new this();
    }
    constructor() {
      fake.mic = this;
    }
    get isOpen() {
      return this.raw !== null;
    }
    get label() {
      return this.raw ?? "";
    }
    async setDevice(id: string | null) {
      const mine = ++this.turn;
      fake.log.push("mic abrindo");
      await fake.step("mic");
      if (mine !== this.turn) return false;
      if (!this.raw) fake.open += 1;
      this.raw = id ?? "padrão";
      this.asked = this.using = id;
      fake.log.push("mic aberto");
      return true;
    }
    cancelOpening() {
      this.turn += 1;
    }
    lose() {
      const was = this.raw!;
      this.raw = null;
      fake.open -= 1;
      this.onLost?.(was);
    }
    async setSuppression() {}
    async setGate() {}
    setVolume() {}
    setEnabled(on: boolean) {
      this.enabled = on;
    }
    close() {
      this.turn += 1;
      if (this.raw) fake.open -= 1;
      this.raw = null;
      this.onLost = null;
      fake.log.push("mic fecha");
    }
  },
}));

import { call } from "./call.svelte";
import { group } from "./group.svelte";
import { profile } from "./profile.svelte";
import { settings } from "./settings.svelte";

const person = (id: string, channel: string | null, online = true): MemberView => ({
  id, name: id, avatar: null, isMe: id === "eu", online, channel, mic: online, cam: false, screen: false,
});
const offline = (id: string) => person(id, null, false);
/** Chega uma lista do Rust, como pelo `onPresence`. */
function presence(...members: MemberView[]) {
  const list = [person("eu", call.channel), ...members];
  (group as unknown as { announce: (m: MemberView[]) => void }).announce(list);
}
const run = (ms: number) => vi.advanceTimersByTimeAsync(ms);
const visible = () => group.inChannel("geral").map((m) => m.id);
/** A galera te ouve agora: microfone aberto e trilha solta. */
const heard = () => fake.mic!.isOpen && fake.mic!.enabled;
const order = (...what: string[]) => what.map((w) => fake.log.indexOf(w));
const rising = (n: number[]) => n.every((v, i) => v >= 0 && (i === 0 || v > n[i - 1]));

async function enter(channel = "geral") {
  void call.join(channel);
  await run(3000);
  expect(call.channel).toBe(channel);
  fake.log.length = 0;
}

beforeEach(async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "performance"] });
  for (const level of ["info", "warn"] as const) vi.spyOn(console, level).mockImplementation(() => {});
  group.channels = [{ id: "geral", name: "Geral" }, { id: "jogos", name: "Jogos" }] as typeof group.channels;
  Object.assign(settings, { channelSounds: true, touchSounds: true, voiceMode: "aberto", micId: null, videoOnClick: false });
  profile.id = "eu";
  presence();
  fake.log.length = fake.touches.length = fake.lines.length = 0;
  fake.silence = null;
  fake.sound = false;
  alerts.list = [];
});
afterEach(async () => {
  fake.ms = { join: 1, mic: 10, chime: 700, ptt: 1 };
  fake.fail = {};
  fake.voice.clear();
  fake.video = { cam: false, screen: false };
  if (call.deafened) await call.toggleDeafen();
  void call.leave();
  await run(20_000);
  // Nenhum caso pode deixar rastro, seja qual for o caminho.
  expect({ open: fake.open, captures: fake.captures, keys: fake.keys.size, heard: heard(), held: group.held }).toEqual({
    open: 0,
    captures: 0,
    keys: 0,
    heard: false,
    held: {},
  });
  if (call.muted) await call.toggleMute();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("presença que cai com a voz de pé", () => {
  beforeEach(async () => {
    await enter();
    presence(person("ana", "geral"), person("bia", "geral"));
    fake.voice = new Set(["ana", "bia"]);
    await run(2000);
    fake.log.length = 0;
  });

  it("todos offline de uma vez e de volta: ninguém some, cai ou apita", async () => {
    presence(offline("ana"), offline("bia"));
    expect(visible()).toEqual(["eu", "ana", "bia"]);
    expect(group.offline).toEqual([]);
    await run(60_000);
    expect(visible()).toEqual(["eu", "ana", "bia"]);
    presence(person("ana", "geral"), person("bia", "geral"));
    await run(2000);
    expect(visible()).toEqual(["eu", "ana", "bia"]);
    expect(Object.keys(group.held)).toEqual([]);
    expect(fake.log).toEqual([]);
  });

  it("a voz do segurado cai: some da tela e da malha juntos, com um aviso", async () => {
    presence(offline("ana"), offline("bia"));
    await run(3000);
    fake.voice.delete("ana"); // E nenhuma presença nova chega pra contar.
    await run(3000);
    expect(visible()).toEqual(["eu", "bia"]);
    expect(fake.log).toEqual(["malha [bia]", "toca saiu", "tocou saiu"]);
  });

  it("alguém entra no canal no meio da queda dos outros", async () => {
    presence(offline("ana"), offline("bia"));
    presence(offline("ana"), offline("bia"), person("caio", "geral"));
    await run(2000);
    expect(visible().sort()).toEqual(["ana", "bia", "caio", "eu"]);
    expect(fake.log.filter((l) => l.startsWith("toca"))).toEqual(["toca entrou"]);
  });

  it("foi pra outro canal: sai na hora, mesmo com a voz ainda de pé", () => {
    presence(person("ana", "jogos"), person("bia", "geral"));
    expect(visible()).toEqual(["eu", "bia"]);
    expect(fake.log).toEqual(["malha [bia]", "toca saiu"]);
  });

  it("do segurado, a câmera vale pelo que chega e o microfone não se sabe", async () => {
    presence({ ...person("ana", "geral"), cam: true, mic: false }, person("bia", "geral"));
    const ana = () => group.inChannel("geral").find((m) => m.id === "ana")!;
    presence(offline("ana"), offline("bia"));
    expect([ana().cam, ana().mic]).toEqual([true, true]); // `mic: true` não mostra sinal nenhum.
    fake.video = { cam: true, screen: false };
    await run(5000);
    expect(ana().cam).toBe(true);
    fake.video = { cam: false, screen: false }; // Desligou a câmera, e o aviso não chegou.
    await run(1500);
    expect(ana().cam).toBe(false);
    fake.video = { cam: false, screen: true };
    await run(1500);
    expect(ana().screen).toBe(true);
  });

  it("sair do canal larga os segurados", async () => {
    presence(offline("ana"), offline("bia"));
    void call.leave();
    await run(1000);
    expect(group.held).toEqual({});
    expect(group.offline.map((m) => m.id)).toEqual(["ana", "bia"]);
  });
});

describe("o aviso do canal e o microfone", () => {
  it("entrando: já no canal, toca, e só então abre", async () => {
    void call.join("geral");
    await run(500);
    expect(call.channel).toBe("geral");
    expect([call.micOn, call.micInUse, call.transmitting]).toEqual([false, "", false]);
    expect(fake.log).not.toContain("mic true");
    await run(1000);
    expect(rising(order("mic false", "rust entra geral", "toca entrou", "tocou entrou", "mic abrindo", "mic aberto", "mic true"))).toBe(true);
    expect([call.micOn, call.micInUse, heard()]).toEqual([true, "padrão", true]);
  });

  it("saindo: desfaz tudo já, e fecha o microfone só no fim do aviso", async () => {
    await enter();
    void call.leave();
    expect([call.channel, call.micOn, heard()]).toEqual([null, false, false]);
    expect(fake.log).toEqual(["toca saiu", "malha fecha"]);
    await run(600);
    expect(fake.log).toContain("rust sai");
    expect(fake.open).toBe(1);
    await run(200);
    expect(rising(order("tocou saiu", "mic fecha"))).toBe(true);
    expect(fake.open).toBe(0);
  });

  it("aviso que usa o prazo inteiro não é atropelado", async () => {
    fake.ms.chime = 5000;
    void call.join("geral");
    await run(6000);
    expect(rising(order("tocou entrou", "mic abrindo"))).toBe(true);
    fake.log.length = 0;
    void call.leave();
    await run(6000);
    expect(rising(order("tocou saiu", "mic fecha"))).toBe(true);
  });

  it("aviso que não acaba ou que dá erro não segura o microfone", async () => {
    await enter();
    fake.ms.chime = Infinity;
    void call.leave();
    await run(5200);
    expect(fake.open).toBe(0);
    void call.join("geral");
    await run(5200);
    expect(call.micOn).toBe(true);
    Object.assign(fake, { ms: { ...fake.ms, chime: 100 }, fail: { chime: new Error("som") } });
    void call.leave();
    await run(200);
    expect(fake.open).toBe(0);
  });

  it.each([["desligado em Ajustes", () => void (settings.channelSounds = false)], ["com o áudio desligado", () => void call.toggleDeafen()]])(
    "aviso %s: não toca, e fecha na hora",
    async (_, quiet) => {
      await enter();
      quiet();
      void call.leave();
      expect(fake.open).toBe(0);
      await run(1000);
      expect(fake.log.filter((l) => l.startsWith("toca"))).toEqual([]);
    },
  );

  it("voltar antes do fim do aviso, ou trocar de canal, não fecha nem reabre", async () => {
    await enter();
    void call.leave();
    await run(300);
    void call.join("geral");
    await run(3000);
    expect(fake.log.filter((l) => /mic (abrindo|fecha)/.test(l))).toEqual([]);
    expect([call.micOn, fake.open, heard()]).toEqual([true, 1, true]);
    void call.join("jogos");
    await run(3000);
    expect(fake.log.filter((l) => /mic (abrindo|fecha)/.test(l))).toEqual([]);
    expect([call.channel, call.micOn]).toEqual(["jogos", true]);
  });

  it("trocar de canal, ou voltar logo, só solta a voz depois do aviso", async () => {
    await enter();
    void call.join("jogos");
    await run(500);
    expect(fake.log).toContain("toca entrou");
    expect([call.channel, call.micOn, call.micOpening, heard()]).toEqual(["jogos", false, true, false]);
    await run(500);
    expect([call.micOn, call.micOpening, heard()]).toEqual([true, false, true]);
    void call.leave();
    await run(300);
    void call.join("geral");
    await run(500);
    expect(heard()).toBe(false);
    await run(500);
    expect([fake.open, heard()]).toEqual([1, true]);
  });

  it("voltar com outro microfone escolhido, e ele falhar: segue falando pelo de antes", async () => {
    await enter();
    settings.micId = "headset";
    fake.fail.mic = new DOMException("", "NotReadableError");
    void call.join("jogos");
    await run(3000);
    expect([call.micOn, call.micMissing, call.micInUse, heard()]).toEqual([true, false, "padrão", true]);
  });

  it.each([300, 1200])("trocar de canal aos %i ms, com ele por abrir ou abrindo, aproveita o mesmo pedido", async (ms) => {
    fake.ms.mic = 1000;
    void call.join("geral");
    await run(ms);
    void call.join("jogos");
    await run(4000);
    expect(fake.log.filter((l) => l === "mic abrindo")).toHaveLength(1);
    expect([call.channel, call.micOn, call.micOpening, heard()]).toEqual(["jogos", true, false, true]);
  });

  it("voltar com outro microfone escolhido abre o novo", async () => {
    await enter();
    void call.leave();
    settings.micId = "headset";
    await run(300);
    void call.join("geral");
    await run(3000);
    expect([call.micInUse, fake.open]).toEqual(["headset", 1]);
  });

  it.each([0, 1, 100, 699, 701, 705, 715, 800])("entrar e sair %i ms depois não deixa microfone aberto", async (ms) => {
    void call.join("geral");
    await run(ms);
    const opened = fake.open;
    void call.leave();
    expect(heard()).toBe(false);
    await run(50);
    // Ainda abrindo: desistiu na hora, e ele não acende depois.
    expect(fake.open).toBe(opened);
    if (!opened) expect(fake.log).toContain("mic fecha");
    await run(5000);
    expect([call.channel, fake.open, heard()]).toEqual([null, 0, false]);
  });
});

describe("o que a galera ouve", () => {
  it("mudo cala a trilha, e tirar o mudo solta", async () => {
    await enter();
    expect(heard()).toBe(true);
    void call.toggleMute();
    expect(heard()).toBe(false); // Já, sem esperar nada.
    await run(1);
    expect([call.muted, heard(), fake.log.at(-1)]).toEqual([true, false, "mic false"]);
    await call.toggleMute();
    await run(1);
    expect([call.muted, heard(), fake.log.at(-1)]).toEqual([false, true, "mic true"]);
  });

  it("entrar já no mudo não solta nem por um instante", async () => {
    await call.toggleMute();
    void call.join("geral");
    for (let i = 0; i < 30; i++) {
      await run(50);
      expect(fake.mic!.enabled).toBe(false);
    }
    expect([call.micOn, call.muted]).toEqual([true, true]);
  });

  it("desligar o áudio cala; ligar de novo volta pra escolha de antes", async () => {
    await enter();
    await call.toggleDeafen();
    expect([call.muted, heard()]).toEqual([true, false]);
    await call.toggleDeafen();
    expect([call.muted, heard()]).toEqual([false, true]);
    await call.toggleMute();
    await call.toggleDeafen();
    await call.toggleDeafen();
    expect([call.muted, heard()]).toEqual([true, false]);
  });

  it("apertar pra falar: só com a tecla, e nunca no mudo", async () => {
    settings.voiceMode = "apertar";
    await enter();
    expect([heard(), call.transmitting]).toEqual([false, false]);
    fake.press!(true);
    expect([heard(), call.transmitting]).toEqual([true, true]);
    fake.press!(false);
    expect([heard(), call.transmitting]).toEqual([false, false]);
    await call.toggleMute();
    fake.press!(true);
    expect([heard(), call.transmitting]).toEqual([false, false]);
  });

  it("sair com a tecla apertada cala, e ela não solta o próximo", async () => {
    settings.voiceMode = "apertar";
    await enter();
    fake.press!(true);
    void call.leave();
    expect(heard()).toBe(false);
    fake.press!(true);
    expect(heard()).toBe(false);
    await run(2000);
    await enter();
    expect(heard()).toBe(false);
  });

  it("sair fecha a câmera e a tela", async () => {
    await enter();
    void call.toggleCam();
    void call.toggleScreen();
    await run(100);
    expect([call.camOn, call.screenOn, fake.captures]).toEqual([true, true, 2]);
    void call.leave();
    expect([call.camOn, call.screenOn, fake.captures]).toEqual([false, false, 0]);
  });
});

describe("sem microfone", () => {
  it("entra ouvindo e, pelo botão, liga depois", async () => {
    fake.fail.mic = new DOMException("", "NotFoundError");
    void call.join("geral");
    await run(2000);
    expect([call.channel, call.micMissing, call.muted, call.micOn]).toEqual(["geral", true, true, false]);
    expect(call.error).toMatch(/só ouvindo/);
    expect(fake.log).not.toContain("mic true");
    void call.toggleMute();
    await run(100);
    expect([call.micMissing, call.muted]).toEqual([true, true]);
    fake.fail = {};
    void call.toggleMute();
    await run(100);
    expect([call.micMissing, call.muted, call.micOn, call.error, heard()]).toEqual([false, false, true, null, true]);
    expect(fake.log.at(-1)).toBe("mic true");
  });

  it("microfone que nunca responde: avisa, e se responder depois vem no mudo", async () => {
    fake.ms.mic = 30_000;
    void call.join("geral");
    await run(10_000);
    expect([call.channel, call.micMissing]).toEqual(["geral", true]);
    await run(30_000);
    expect([call.micMissing, call.muted, heard()]).toEqual([false, true, false]);
    void call.toggleMute();
    await run(10);
    expect(heard()).toBe(true);
  });

  it("só ouvindo e trocando de canal: se o microfone abrir, vem no mudo", async () => {
    fake.fail.mic = new DOMException("", "NotFoundError");
    void call.join("geral");
    await run(2000);
    fake.fail = {};
    void call.join("jogos");
    await run(3000);
    expect([call.channel, call.micMissing, call.micOn, call.muted, heard()]).toEqual(["jogos", false, true, true, false]);
    expect(call.error).toMatch(/clique no botão/);
    await call.toggleMute();
    expect([call.muted, heard(), call.error]).toEqual([false, true, null]);
  });

  it("sair e entrar de novo é pedir pra falar", async () => {
    fake.fail.mic = new DOMException("", "NotFoundError");
    void call.join("geral");
    await run(2000);
    void call.leave();
    await run(3000);
    fake.fail = {};
    await enter();
    expect([call.muted, heard()]).toEqual([false, true]);
  });

  it("desligar e ligar o áudio não finge que há microfone", async () => {
    fake.fail.mic = new DOMException("", "NotFoundError");
    void call.join("geral");
    await run(2000);
    await call.toggleDeafen();
    await call.toggleDeafen();
    expect([call.muted, call.micMissing]).toEqual([true, true]);
  });

  it("desconectado na chamada: abre o padrão no mudo, e só um clique solta", async () => {
    settings.micId = "headset";
    await enter();
    fake.mic!.lose();
    expect([call.muted, call.micOpening]).toEqual([true, true]);
    await run(100);
    expect([call.micInUse, call.micOn, call.micMissing, call.muted, heard()]).toEqual(["padrão", true, false, true, false]);
    expect(call.error).toMatch(/headset.*desconectado.*clique no botão/);
    expect(settings.micId).toBe("headset");
    expect(fake.log).not.toContain("mic true");
    // Trocar de canal não sai atrás do que sumiu, nem solta a voz.
    fake.log.length = 0;
    void call.join("jogos");
    await run(3000);
    expect(fake.log).not.toContain("mic abrindo");
    expect(heard()).toBe(false);
    await call.toggleMute();
    expect([call.muted, heard(), call.error]).toEqual([false, true, null]);
  });

  it("escolher outro em Ajustes depois de perder o de antes volta a falar", async () => {
    await enter();
    fake.mic!.lose();
    await run(100);
    const applied = call.applySettings({ ...settings.snapshot(), micId: "mesa" });
    await run(100);
    expect(await applied).toEqual({});
    expect([call.micInUse, call.muted, heard()]).toEqual(["mesa", false, true]);
  });

  it("desconectado e sem nenhum outro: fica ouvindo", async () => {
    await enter();
    fake.fail.mic = new DOMException("", "NotFoundError");
    fake.mic!.lose();
    await run(2000);
    expect([call.channel, call.micMissing]).toEqual(["geral", true]);
    expect(fake.log.at(-1)).toBe("mic false");
  });
});

describe("entradas e saídas que se cruzam", () => {
  it("sair enquanto o Rust ainda entra: termina fora, sem tocar entrou", async () => {
    fake.ms.join = 500;
    void call.join("geral");
    await run(100);
    expect(call.joining).toBe(true);
    void call.leave();
    expect(call.joining).toBe(false);
    await run(3000);
    expect(call.channel).toBeNull();
    expect(fake.log.filter((l) => /rust|toca/.test(l))).toEqual(["rust entra geral", "rust sai"]);
  });

  it("sair com a tecla ainda sendo registrada solta ela; entrar de novo registra uma vez", async () => {
    settings.voiceMode = "apertar";
    fake.ms.ptt = 500;
    void call.join("geral");
    await run(100);
    void call.leave();
    await run(3000);
    expect([...fake.keys]).toEqual([]);
    void call.join("geral");
    await run(100);
    void call.leave();
    void call.join("geral");
    await run(3000);
    expect([...fake.keys]).toEqual(["F8"]);
    expect(call.error).toBeNull();
  });

  it("sair, entrar e sair seguidos: o último vale", async () => {
    await enter();
    void call.leave();
    void call.join("jogos");
    await run(0);
    void call.leave();
    await run(5000);
    expect([call.channel, call.joining]).toEqual([null, false]);
    expect(fake.log.filter((l) => l.startsWith("rust")).at(-1)).toBe("rust sai");
  });

  it("trocar pra um canal que não existe mais fica onde estava", async () => {
    await enter();
    await call.join("apagado");
    expect([call.channel, call.joining]).toEqual(["geral", false]);
    expect(call.error).toBeTruthy();
    expect(fake.log).toEqual([]);
  });

  it("troca que falha no Rust: fora de tudo, com o motivo, e dá pra entrar de novo", async () => {
    await enter();
    fake.fail.join = "sem rede";
    void call.join("jogos");
    await run(100);
    expect([call.channel, call.joining, call.micOn, fake.open, call.error]).toEqual([null, false, false, 0, expect.stringMatching(/sem rede\. Tente de novo/)]);
    expect(fake.log.at(-1)).toBe("rust sai");
    fake.fail = {};
    await enter();
  });

  it("canal apagado por alguém: sai dele", async () => {
    await enter();
    group.channels = [{ id: "jogos", name: "Jogos" }] as typeof group.channels;
    presence();
    await run(2000);
    expect(call.channel).toBeNull();
  });
});

describe("borda no apertar pra falar", () => {
  it("a minha acende com a tecla, mesmo em silêncio, e conta pros outros", async () => {
    settings.voiceMode = "apertar";
    await enter();
    fake.press!(true);
    expect([call.speaking[profile.id], fake.pulse.talking]).toEqual([true, true]);
    fake.press!(false);
    expect([!!call.speaking[profile.id], fake.pulse.talking]).toEqual([false, false]);
    await call.toggleMute();
    fake.press!(true);
    expect([!!call.speaking[profile.id], fake.pulse.talking]).toEqual([false, false]);
  });

  it("com microfone aberto, silêncio não acende nada", async () => {
    await enter();
    expect([heard(), !!call.speaking[profile.id], fake.pulse.talking]).toEqual([true, false, false]);
  });

  it("a do outro acende e apaga pelo aviso dele", async () => {
    await enter();
    presence(person("ana", "geral"));
    fake.hooks!.onPulse("ana", { talking: true, viewing: [] });
    expect(call.speaking.ana).toBe(true);
    fake.hooks!.onPulse("ana", { talking: false, viewing: [] });
    expect(!!call.speaking.ana).toBe(false);
    fake.hooks!.onPulse("ana", { talking: true, viewing: [] });
    presence(); // Saiu com a tecla apertada.
    expect(!!call.speaking.ana).toBe(false);
  });
});

describe("quem está assistindo", () => {
  const live = (id: string) => ({ ...person(id, "geral"), screen: true });
  const watching = (id: string) => call.viewersOf(id).map((m) => m.id);

  it("conta a tela que eu recebo, e para 30 s depois de esconder a janela", async () => {
    await enter();
    presence(live("ana"), person("bia", "geral"));
    expect([fake.pulse.viewing, watching("ana")]).toEqual([["ana"], ["eu"]]);
    call.setWindowShown(false);
    await run(20_000);
    call.setWindowShown(true); // Só uma olhada em outra janela.
    await run(60_000);
    expect(fake.pulse.viewing).toEqual(["ana"]);
    call.setWindowShown(false);
    await run(31_000);
    expect([fake.pulse.viewing, watching("ana")]).toEqual([[], []]);
    call.setWindowShown(true);
    expect(fake.pulse.viewing).toEqual(["ana"]);
    presence(person("ana", "geral"), person("bia", "geral"));
    expect(fake.pulse.viewing).toEqual([]);
  });

  it("com ver só ao clicar, só depois do clique", async () => {
    settings.videoOnClick = true;
    await enter();
    presence(live("ana"));
    expect(fake.pulse.viewing).toEqual([]);
    call.setWatching("ana", "screen", true);
    expect(fake.pulse.viewing).toEqual(["ana"]);
    call.setWatching("ana", "screen", false);
    expect(fake.pulse.viewing).toEqual([]);
    expect(fake.touches).toEqual(["assistir", "desligou"]);
  });

  it("na minha tela: som quando entra e sai, menos pra quem já estava ou saiu do canal", async () => {
    await enter();
    presence(person("ana", "geral"), person("bia", "geral"));
    void call.toggleScreen();
    await run(100);
    fake.touches.length = 0;
    fake.hooks!.onPulse("ana", { talking: false, viewing: ["eu"] });
    await run(4000);
    expect([watching("eu"), fake.touches]).toEqual([["ana"], []]);
    fake.hooks!.onPulse("bia", { talking: false, viewing: ["eu"] });
    await run(1000);
    expect([watching("eu"), fake.touches]).toEqual([["ana", "bia"], ["plateia_entrou"]]);
    fake.hooks!.onPulse("bia", { talking: false, viewing: [] });
    await run(1000);
    expect(fake.touches).toEqual(["plateia_entrou", "plateia_saiu"]);
    presence(person("bia", "geral"));
    await run(1000);
    expect([watching("eu"), fake.touches.length]).toEqual([[], 2]);
    // Voltou sem abrir a tela: não conta o que via antes de sair.
    presence(person("ana", "geral"), person("bia", "geral"));
    await run(1000);
    expect(watching("eu")).toEqual([]);
  });
});

describe("avisos da chamada", () => {
  it("o aviso da câmera some quando ela abre", async () => {
    await enter();
    fake.fail.camera = new DOMException("", "NotReadableError");
    void call.toggleCam();
    await run(100);
    expect([call.camOn, call.error]).toEqual([false, expect.stringMatching(/câmera/)]);
    fake.fail.camera = undefined;
    void call.toggleCam();
    await run(100);
    expect([call.camOn, call.error]).toEqual([true, null]);
  });

  it("clicar num canal que sumiu não apaga o aviso do microfone", async () => {
    fake.fail.mic = new DOMException("", "NotFoundError");
    await enter();
    const { channels } = group;
    group.channels = [{ id: "geral", name: "Geral" }];
    await call.join("apagado");
    expect([call.channel, call.error]).toEqual(["geral", "Esse canal não existe mais."]);
    group.channels = channels;
    fake.fail.mic = undefined;
    void call.toggleMute();
    await run(1000);
    expect([call.micMissing, call.error]).toEqual([false, null]);
  });
});

describe("Ajustes", () => {
  it("aplicar grava todos os campos", async () => {
    const before = settings.snapshot();
    const devices = ["micId", "camId", "speakerId"];
    const next = Object.fromEntries(
      Object.entries(before).map(([key, value]) => [
        key,
        devices.includes(key) ? value
        : typeof value === "boolean" ? !value
        : typeof value === "number" ? value - 0.5
        : key.endsWith("Quality") ? "leve"
        : key === "voiceMode" ? "apertar"
        : key === "pttKey" ? "F9"
        : value,
      ]),
    ) as typeof before;
    const applied = call.applySettings(next);
    await run(100);
    expect(await applied).toEqual({});
    expect(settings.snapshot()).toEqual(next);
    expect(JSON.parse(localStorage.getItem("jambo.settings")!)).toEqual(next);
    void call.applySettings(before);
    await run(100);
    expect(settings.snapshot()).toEqual(before);
  });
});

describe("nenhum erro sem aviso", () => {
  it("a tela não abriu: avisa, menos quando a pessoa cancelou", async () => {
    await enter();
    fake.fail.screen = new DOMException("Permission denied by user", "NotAllowedError");
    void call.toggleScreen();
    await run(100);
    expect(alerts.list).toEqual([]);
    fake.fail.screen = new DOMException("Could not start", "NotReadableError");
    void call.toggleScreen();
    await run(100);
    expect([call.screenOn, alerts.list]).toEqual([false, ["screen"]]);
    fake.fail.screen = undefined;
    void call.toggleScreen();
    await run(100);
    expect([call.screenOn, alerts.list]).toEqual([true, []]);
  });

  it("a câmera foi desconectada: desliga e avisa; desligar pelo botão não avisa", async () => {
    await enter();
    void call.toggleCam();
    await run(100);
    await call.toggleCam();
    expect(alerts.list).toEqual([]);
    void call.toggleCam();
    await run(100);
    fake.tracks[0].drop();
    expect([call.camOn, fake.captures, alerts.list]).toEqual([false, 0, ["camera_gone"]]);
  });

  it("o som da tela caiu no meio: a tela continua, com o aviso; parar a tela não avisa", async () => {
    await enter();
    fake.sound = true;
    void call.toggleScreen();
    await run(100);
    expect([call.screenHasSound, call.screenNote]).toEqual([true, null]);
    fake.tracks[1].drop();
    expect([call.screenOn, call.screenHasSound, call.screenNote]).toEqual([true, false, expect.stringMatching(/parou/)]);
    await call.toggleScreen();
    void call.toggleScreen();
    await run(100);
    const [, sound] = fake.tracks;
    await call.toggleScreen();
    sound.drop();
    expect(call.screenNote).toBeNull();
  });

  it("o canal não soube do mudo: avisa até conseguir", async () => {
    await enter();
    fake.fail.media = "sem rede";
    await call.toggleMute();
    await run(10);
    expect(alerts.list).toEqual(["state_unsent"]);
    fake.fail.media = undefined;
    await call.toggleMute();
    await run(10);
    expect(alerts.list).toEqual([]);
  });
});

describe("tela sem som", () => {
  it.each([["protegido", /eco/], ["sem-suporte", /WebView2/], ["windows-10", /Windows 11/], ["janela-do-app", /voz da galera/]])("%s: diz o motivo até fechar ou parar", async (why, text) => {
    await enter();
    fake.silence = why;
    void call.toggleScreen();
    await run(60_000);
    expect(call.screenNote).toMatch(text);
    call.dismissScreenNote();
    expect(call.screenNote).toBeNull();
    await call.toggleScreen();
    void call.toggleScreen();
    await run(100);
    expect(call.screenNote).toMatch(text);
    await call.toggleScreen();
    expect(call.screenNote).toBeNull();
  });

  it("opção não marcada: só uma dica, que some", async () => {
    await enter();
    fake.silence = "nao-marcado";
    void call.toggleScreen();
    await run(1000);
    expect(call.screenNote).toMatch(/opção de áudio/);
    await run(15_000);
    expect(call.screenNote).toBeNull();
  });
});

describe("aparelhos que mudam no meio da chamada", () => {
  const plug = (...ids: string[]) => {
    settings.devices = { mics: ids.map((deviceId) => ({ deviceId }) as MediaDeviceInfo), cams: [], speakers: [] };
    settings.onDevices();
  };
  afterEach(() => void (settings.devices = { mics: [], cams: [], speakers: [] }));

  it("no padrão do Windows, vai atrás do padrão novo sem mexer no mudo", async () => {
    await enter();
    call.defaultMicMoved();
    await run(100);
    expect(fake.log.filter((l) => l === "mic abrindo")).toHaveLength(1);
    expect([call.micOn, call.muted, heard(), fake.open]).toEqual([true, false, true, 1]);
    await call.toggleMute();
    call.defaultMicMoved();
    await run(100);
    expect([call.muted, heard()]).toEqual([true, false]);
  });

  it("com outro escolhido, o padrão pode mudar à vontade", async () => {
    settings.micId = "headset";
    await enter();
    call.defaultMicMoved();
    plug("headset", "mesa");
    await run(100);
    expect([fake.log.filter((l) => l === "mic abrindo"), call.micInUse]).toEqual([[], "headset"]);
  });

  it("o escolhido sumiu e voltou: volta pra ele, ainda no mudo até clicar", async () => {
    settings.micId = "headset";
    await enter();
    fake.mic!.lose();
    plug("mesa");
    await run(100);
    expect(call.micInUse).toBe("padrão");
    plug("mesa", "headset");
    await run(100);
    expect([call.micInUse, call.muted, heard()]).toEqual(["headset", true, false]);
    await call.toggleMute();
    expect(heard()).toBe(true);
  });

  it("o padrão novo não abre: segue falando pelo de antes", async () => {
    await enter();
    fake.fail.mic = new DOMException("", "NotReadableError");
    call.defaultMicMoved();
    await run(100);
    expect([call.micOn, call.micOpening, heard()]).toEqual([true, false, true]);
  });

  it("fora da chamada não abre nada", async () => {
    call.defaultMicMoved();
    plug("headset");
    await run(100);
    expect(fake.open).toBe(0);
  });

  it("saída desconectada: usa a padrão, avisa e volta sozinha", async () => {
    settings.speakerId = "caixa";
    await enter();
    const outs = (...ids: string[]) => {
      settings.devices = { mics: [], cams: [], speakers: ids.map((deviceId) => ({ deviceId }) as MediaDeviceInfo) };
      settings.onDevices();
    };
    outs(""); // Sem permissão, a lista não tem ids: não dá pra dizer que sumiu.
    expect([settings.speakerInUse, call.error]).toEqual(["caixa", null]);
    outs("fone");
    expect(settings.speakerInUse).toBeNull();
    expect(call.error).toMatch(/padrão do Windows/);
    outs("fone", "caixa");
    expect([settings.speakerInUse, call.error]).toEqual(["caixa", null]);
    settings.speakerId = null;
  });
});

describe("sons de interação e registro", () => {
  it("ligar e desligar tocam; desligados em Ajustes ou com o áudio desligado, não", async () => {
    await enter();
    fake.touches.length = 0;
    await call.toggleMute();
    await call.toggleMute();
    await call.toggleDeafen();
    call.touch("assistir");
    await call.toggleDeafen();
    expect(fake.touches).toEqual(["desligou", "ligou", "desligou", "ligou"]);
    settings.touchSounds = false;
    await call.toggleMute();
    await call.toggleMute();
    expect(fake.touches).toHaveLength(4);
  });

  it("uma linha ao entrar, uma a cada 10 s e uma ao sair", async () => {
    void call.join("geral");
    await run(25_000);
    void call.leave();
    await run(30_000);
    expect(fake.lines.map((l) => l.o)).toEqual(["entrou", "medida", "medida", "saiu"]);
  });
});
