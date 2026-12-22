/**
 * A malha com um `RTCPeerConnection` de mentira: dois ou mais PCs na mesma
 * memória, com uma rede que dá pra atrasar, perder e cortar. O falso só conecta
 * quando as duas pontas aplicaram a descrição uma da outra, e recusa uma oferta
 * com menos linhas do que as já combinadas, como o de verdade.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { Mesh, TALKING_MS, VOICE_DOWN_MS } from "./mesh";

const all = new Set<FakePC>();
let nextOrigin = 1;

class FakePC {
  readonly origin = String(nextOrigin++);
  private version = 1;
  private lines: { sender: object; direction: string }[] = [];
  private dirty = false;
  signalingState = "stable";
  connectionState = "new";
  localDescription: Desc | null = null;
  remoteDescription: Desc | null = null;
  currentRemoteDescription: Desc | null = null;
  onnegotiationneeded: (() => void) | null = null;
  onicecandidate: ((e: { candidate: unknown }) => void) | null = null;
  onconnectionstatechange: (() => void) | null = null;
  ontrack: ((e: unknown) => void) | null = null;

  constructor() {
    all.add(this);
  }

  addTrack() {
    const sender = {
      replaceTrack: async () => {},
      getParameters: () => ({ encodings: [{}] }),
      setParameters: async () => {},
    };
    this.lines.push({ sender, direction: "sendrecv" });
    this.need();
    return sender;
  }
  getTransceivers() {
    return this.lines;
  }
  restartIce() {
    this.need();
  }

  private need() {
    this.dirty = true;
    setTimeout(() => {
      if (this.dirty && this.signalingState === "stable") this.onnegotiationneeded?.();
    }, 0);
  }

  async setLocalDescription() {
    this.open();
    const type = this.signalingState === "have-remote-offer" ? "answer" : "offer";
    const count = Math.max(this.lines.length, linesOf(this.remoteDescription), linesOf(this.localDescription));
    this.localDescription = describe_(type, this.origin, ++this.version, count);
    this.dirty = false;
    this.signalingState = type === "answer" ? "stable" : "have-local-offer";
    if (type === "answer") this.currentRemoteDescription = this.remoteDescription;
    this.onicecandidate?.({ candidate: { toJSON: () => ({ candidate: `de ${this.origin}` }) } });
    link();
  }

  async setRemoteDescription(d: Desc) {
    this.open();
    if (d.type === "answer" && this.signalingState !== "have-local-offer") throw new Error("InvalidStateError");
    if (linesOf(d) < linesOf(this.currentRemoteDescription)) throw new Error("InvalidAccessError");
    this.remoteDescription = d;
    this.signalingState = d.type === "offer" ? "have-remote-offer" : "stable";
    if (d.type === "answer") this.currentRemoteDescription = d;
    link();
  }

  async addIceCandidate() {
    if (!this.remoteDescription) throw new Error("InvalidStateError");
  }

  private open() {
    if (this.signalingState === "closed") throw new Error("fechada");
  }
  /** Bytes de vídeo que chegaram, por trilha. */
  video: Record<string, number> = {};
  async getStats() {
    return new Map(
      Object.entries(this.video).map(([trackIdentifier, bytesReceived]) => [
        trackIdentifier,
        { type: "inbound-rtp", kind: "video", trackIdentifier, bytesReceived },
      ]),
    );
  }

  close() {
    this.signalingState = "closed";
    this.connectionState = "closed";
    all.delete(this);
  }
  become(state: string) {
    if (this.connectionState === state || this.signalingState === "closed") return;
    this.connectionState = state;
    this.onconnectionstatechange?.();
  }
}

type Desc = { type: string; sdp: string; toJSON: () => { type: string; sdp: string } };
const linesOf = (d: Desc | null) => d?.sdp.match(/^m=/gm)?.length ?? 0;
function describe_(type: string, origin: string, version: number, lines: number): Desc {
  const plain = { type, sdp: `v=0\r\no=- ${origin} ${version} IN IP4 127.0.0.1\r\n${"m=x\r\n".repeat(lines)}` };
  return { ...plain, toJSON: () => plain };
}

let cable = true;
const remote = (pc: FakePC) => /o=- (\d+)/.exec(pc.currentRemoteDescription?.sdp ?? "")?.[1];
function link() {
  if (!cable) return;
  for (const a of all) {
    const b = [...all].find((x) => x.origin === remote(a));
    if (b && remote(b) === a.origin && a.signalingState === "stable" && b.signalingState === "stable") {
      a.become("connected");
      b.become("connected");
    }
  }
}

/** Um PC do grupo, com a malha dele. */
class Pc {
  readonly mesh: Mesh;
  readonly states: Record<string, string> = {};
  closed: string[] = [];
  retries = 0;
  /** O que cada um contou de si: se fala e que telas vê. */
  pulses: Record<string, string> = {};
  constructor(readonly id: string) {
    const audio = { id: `voz-${id}`, getAudioTracks: () => [{ id }], getVideoTracks: () => [] };
    this.mesh = new Mesh(id, [], audio as unknown as MediaStream, {
      send: (to, payload) => net.send(id, to, payload),
      onMedia: () => {},
      onClosed: (who) => {
        this.closed.push(who);
        delete this.states[who];
      },
      onState: (who, state) => (this.states[who] = state),
      onRetry: () => (this.retries += 1),
      onPulse: (who, p) => (this.pulses[who] = `${p.talking ? "fala" : "quieto"} ${p.viewing}`),
    });
    net.pcs.set(id, this);
  }
}

const net = {
  pcs: new Map<string, Pc>(),
  /** O que fazer com cada mensagem: entregar, perder ou segurar. */
  rule: (_: { from: string; to: string; message: Record<string, unknown> }): "vai" | "perde" | "espera" => "vai",
  waiting: [] as [string, string, string][],
  delay: () => 20,
  send(from: string, to: string, payload: string) {
    const what = net.rule({ from, to, message: JSON.parse(payload) });
    if (what === "espera") net.waiting.push([from, to, payload]);
    if (what === "vai") setTimeout(() => void net.pcs.get(to)?.mesh.handleSignal(from, payload), net.delay());
  },
  release() {
    net.rule = () => "vai";
    for (const [from, to, payload] of net.waiting.splice(0)) void net.pcs.get(to)?.mesh.handleSignal(from, payload);
  },
};

const run = (ms: number) => vi.advanceTimersByTimeAsync(ms);
const mine = (pc: Pc) => Object.entries(pc.states);

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "performance"] });
  vi.stubGlobal("window", globalThis);
  vi.stubGlobal("RTCPeerConnection", FakePC);
  vi.stubGlobal("MediaStream", class { id = `selo-${nextOrigin++}`; });
  vi.spyOn(console, "info").mockImplementation(() => {});
  vi.spyOn(console, "warn").mockImplementation(() => {});
  cable = true;
  all.clear();
  net.pcs.clear();
  net.waiting = [];
  net.rule = () => "vai";
  net.delay = () => 20;
});
afterEach(() => {
  for (const pc of net.pcs.values()) pc.mesh.closeAll();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

/** Dois PCs já conversando. O de id menor é o que manda recomeçar. */
async function pair(): Promise<[Pc, Pc]> {
  const [a, z] = [new Pc("a"), new Pc("z")];
  a.mesh.reconcile(["z"]);
  z.mesh.reconcile(["a"]);
  await run(1000);
  expect([mine(a), mine(z)]).toEqual([[["z", "connected"]], [["a", "connected"]]]);
  return [a, z];
}

describe("Mesh", () => {
  it("liga mesmo com os dois oferecendo ao mesmo tempo", async () => {
    await pair();
    expect(all.size).toBe(2);
  });

  it.each([["a", "z"], ["z", "a"]])("sinal antes da presença (%s espera %s) liga sem perder a oferta", async (me, other) => {
    const [late, early] = [new Pc(me), new Pc(other)];
    early.mesh.reconcile([me]);
    await run(700);
    expect(mine(late)).toEqual([]); // Ainda não abriu nada.
    late.mesh.reconcile([other]);
    await run(500);
    expect(mine(late)).toEqual([[other, "connected"]]);
    expect(mine(early)).toEqual([[me, "connected"]]);
    expect(early.retries + late.retries).toBe(0);
  });

  it("quem não está no meu canal não abre voz, por mais que insista", async () => {
    const [a, z] = [new Pc("a"), new Pc("z")];
    z.mesh.reconcile(["a"]);
    await run(60_000);
    expect(z.retries).toBeGreaterThan(2);
    expect(mine(a)).toEqual([]);
    expect([...all].every((pc) => pc.connectionState === "new")).toBe(true);
  });

  it("oferta perdida: o vigia manda de novo", async () => {
    const [a, z] = [new Pc("a"), new Pc("z")];
    net.rule = ({ message }) => (message.description ? "perde" : "vai");
    a.mesh.reconcile(["z"]);
    z.mesh.reconcile(["a"]);
    await run(5000);
    expect(a.states.z).not.toBe("connected");
    net.rule = () => "vai";
    await run(12_000);
    expect(a.states.z).toBe("connected");
  });

  it.each([["a", "z"], ["z", "a"]])("%s não vê %s sair e voltar: religa na hora", async (me, other) => {
    const pcs = await pair();
    const [still, back] = me === "a" ? pcs : [pcs[1], pcs[0]];
    const cam = { getVideoTracks: () => [{ id: "cam" }], getAudioTracks: () => [] };
    still.mesh.setVideo("cam", cam as unknown as MediaStream);
    await run(500);
    back.mesh.reconcile([]);
    await run(100);
    back.mesh.reconcile([me]);
    await run(1500);
    expect(back.states[me]).toBe("connected");
    expect(still.states[other]).toBe("connected");
    expect(still.retries + back.retries).toBe(0);
  });

  it.each([["a", "z"], ["z", "a"]])("%s não vê %s sair e voltar, com a rede fora de ordem: 40 vezes, nenhuma lenta", async (me, other) => {
    let seed = 1;
    const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
    net.delay = () => 50 + random() * 500;
    const pcs = [new Pc("a"), new Pc("z")];
    pcs[0].mesh.reconcile(["z"]);
    pcs[1].mesh.reconcile(["a"]);
    await run(5000);
    const [still, back] = me === "a" ? pcs : [pcs[1], pcs[0]];
    const slow: number[] = [];
    for (let i = 0; i < 40; i++) {
      back.mesh.reconcile([]);
      await run(random() * 400);
      back.mesh.reconcile([me]);
      await run(2500);
      if (back.states[me] !== "connected" || still.states[other] !== "connected") slow.push(i);
      await run(1000);
      if (back.states[me] !== "connected") slow.push(i); // Ligou e caiu.
    }
    expect(slow).toEqual([]);
  });

  it("recomeço atrasado não derruba a conexão que já nasceu", async () => {
    const [a, z] = await pair();
    net.rule = ({ message }) => (message.reset ? "espera" : "vai");
    a.mesh.retry("z");
    await run(5000); // Bem depois de a conexão nova deixar de ser novidade.
    expect(z.states.a).toBe("connected");
    z.closed = [];
    net.release();
    await run(1000);
    expect([z.states.a, z.closed]).toEqual(["connected", []]);
  });

  it("recomeço de uma versão antiga, que não diz de qual conexão fala, ainda vale", async () => {
    const [, z] = await pair();
    z.closed = [];
    await run(5000);
    await z.mesh.handleSignal("a", JSON.stringify({ reset: "fazer" }));
    expect(z.closed).toEqual(["a"]);
    await run(1000);
    expect(z.states.a).toBe("connected");
  });

  it("sobra de quem saiu não atrapalha a volta", async () => {
    const [a, z] = await pair();
    net.rule = () => "espera";
    z.mesh.retry("a"); // Mensagens no ar enquanto os dois fecham.
    a.mesh.setVideo("cam", null);
    a.mesh.reconcile([]);
    z.mesh.reconcile([]);
    net.release();
    await run(200);
    expect(all.size).toBe(0);
    a.mesh.reconcile(["z"]);
    z.mesh.reconcile(["a"]);
    await run(1000);
    expect(a.states.z).toBe("connected");
  });

  it("jambo só vale de quem está no canal", async () => {
    const hits: string[] = [];
    const a = new Pc("a");
    (a.mesh as unknown as { hooks: { onJambo: (id: string) => void } }).hooks.onJambo = (id) => hits.push(id);
    const jambo = JSON.stringify({ jambo: { at: "a", kind: "cam", x: 0, y: 0 } });
    await a.mesh.handleSignal("z", jambo);
    a.mesh.reconcile(["z"]);
    await a.mesh.handleSignal("z", jambo);
    expect(hits).toEqual(["z"]);
  });

  it("mensagem estragada não derruba nada", async () => {
    const a = new Pc("a");
    for (const raw of ["", "null", "{", "7", "[]"]) await a.mesh.handleSignal("z", raw);
    a.mesh.reconcile(["z"]);
    for (const raw of ["", "null", "{", "7", "[]"]) await a.mesh.handleSignal("z", raw);
    expect(mine(a)).toEqual([["z", "new"]]);
  });
});

describe("voiceUp", () => {
  it("nunca conectou não conta como de pé", async () => {
    const a = new Pc("a");
    a.mesh.reconcile(["z"]);
    expect(a.mesh.voiceUp("z")).toBe(false);
    expect(a.mesh.voiceUp("ninguém")).toBe(false);
  });

  it("uma queda curta não conta; uma longa, sim", async () => {
    const [a] = await pair();
    cable = false;
    const [pc] = all;
    pc.become("disconnected");
    await run(VOICE_DOWN_MS - 100);
    expect(a.mesh.voiceUp("z")).toBe(true);
    pc.become("connected");
    await run(60_000);
    expect(a.mesh.voiceUp("z")).toBe(true);
    pc.become("disconnected");
    await run(1000);
    pc.become("failed");
    await run(VOICE_DOWN_MS - 1000);
    expect(a.mesh.voiceUp("z")).toBe(false);
  });

  it("recomeçar a conexão não zera nem eterniza a conta", async () => {
    const [a] = await pair();
    cable = false;
    a.mesh.retry("z"); // O lado que manda: recomeça já.
    await run(1000);
    expect(a.states.z).not.toBe("connected");
    expect(a.mesh.voiceUp("z")).toBe(true);
    await run(2500);
    a.mesh.retry("z");
    await run(2000);
    expect(a.mesh.voiceUp("z")).toBe(false);
  });
});

it("videoArriving olha o que chega, não o que a pessoa anunciou", async () => {
  const [a] = await pair();
  const pc = [...all][0];
  const track = { id: "t1" };
  const stream = { id: "s1", getVideoTracks: () => [track], getAudioTracks: () => [], getTracks: () => [track] };
  await a.mesh.handleSignal("z", JSON.stringify({ media: { s1: "cam" } }));
  expect(await a.mesh.videoArriving("z")).toEqual({ cam: false, screen: false });
  pc.ontrack!({ track, streams: [stream] });
  for (let i = 1; i <= 10; i++) {
    pc.video.t1 = i * 1000;
    expect(await a.mesh.videoArriving("z")).toEqual({ cam: true, screen: false });
    await run(1000);
  }
  await run(5000); // Parou de chegar.
  expect(await a.mesh.videoArriving("z")).toEqual({ cam: false, screen: false });
});

describe("pulse", () => {
  it("chega na hora, e quem entra depois também fica sabendo", async () => {
    const [a, z] = await pair();
    a.mesh.setPulse({ talking: true });
    await run(30);
    expect(z.pulses.a).toBe("fala ");
    a.mesh.setPulse({ talking: false, viewing: ["z"] });
    await run(30);
    expect(z.pulses.a).toBe("quieto z");
    const m = new Pc("m");
    a.mesh.reconcile(["z", "m"]);
    m.mesh.reconcile(["a"]);
    await run(4000);
    expect(m.pulses.a).toBe("quieto z");
  });

  it("mensagem perdida se conserta sozinha, e atrasada não desfaz a mais nova", async () => {
    const [a, z] = await pair();
    a.mesh.setPulse({ talking: true });
    await run(30);
    net.rule = ({ message }) => (message.pulse ? "perde" : "vai");
    a.mesh.setPulse({ talking: false });
    await run(100);
    expect(z.pulses.a).toBe("fala ");
    net.rule = () => "vai";
    await run(3100);
    expect(z.pulses.a).toBe("quieto ");
    await z.mesh.handleSignal("a", JSON.stringify({ pulse: { n: 1, talking: true, viewing: [] } }));
    expect(z.pulses.a).toBe("quieto ");
  });

  it("segurar a tecla por muito tempo não apaga; sumir com ela apertada, sim", async () => {
    const [a, z] = await pair();
    a.mesh.setPulse({ talking: true });
    await run(60_000);
    expect(z.pulses.a).toBe("fala ");
    net.rule = () => "perde";
    await run(TALKING_MS + 4000);
    expect(z.pulses.a).toBe("quieto ");
  });

  it("recomeçar a conexão não esquece o que a pessoa está vendo", async () => {
    const [a, z] = await pair();
    a.mesh.setPulse({ viewing: ["z"] });
    await run(15_000);
    net.rule = ({ message }) => (message.pulse ? "perde" : "vai");
    for (const [mine, other] of [[z, "a"], [a, "z"]] as const) {
      z.pulses = {};
      mine.mesh.retry(other);
      await run(2000);
      expect(z.pulses.a).toBe("quieto z");
    }
  });

  it("pulse estragado não derruba nada", async () => {
    const [, z] = await pair();
    for (const pulse of [1, {}, { n: "x", viewing: [] }, { n: 9e15, viewing: "z" }]) {
      await z.mesh.handleSignal("a", JSON.stringify({ pulse }));
    }
    expect(z.pulses).toEqual({});
  });
});
