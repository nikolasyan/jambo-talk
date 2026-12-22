import { beforeEach, describe, expect, it, vi } from "vitest";

import { FakeAudioContext, FakeNode, FakeStream, FakeTrack } from "./fakeAudio";

/**
 * Quanto o compressor do navegador aumenta um som baixo, pela conta da
 * especificação do Web Audio: o que ele tira do som mais alto, elevado a 0,6.
 */
function makeup(node: FakeNode): number {
  const toLinear = (db: number) => 10 ** (db / 20);
  const toDb = (x: number) => 20 * Math.log10(x);
  const [threshold, knee, ratio] = [node.threshold.value, node.knee.value, node.ratio.value];
  const start = toLinear(threshold);
  const bend = (x: number, k: number) => (x < start ? x : start + (1 - Math.exp(-k * (x - start))) / k);
  const slope = (x: number, k: number) => (toDb(bend(x * 1.001, k)) - toDb(bend(x, k))) / (toDb(x * 1.001) - toDb(x));
  // Acha a curva que chega na proporção pedida no fim do joelho.
  const end = toLinear(threshold + knee);
  let [low, high] = [0.1, 10_000];
  for (let i = 0; i < 60; i++) {
    const middle = Math.sqrt(low * high);
    if (slope(end, middle) < 1 / ratio) high = middle;
    else low = middle;
  }
  const k = Math.sqrt(low * high);
  const full = end >= 1 ? bend(1, k) : toLinear(toDb(bend(end, k)) + (0 - toDb(end)) / ratio);
  return (1 / full) ** 0.6;
}

/** Ganho de ponta a ponta pra um som baixo, seguindo os fios. */
function gainOf(ctx: FakeAudioContext): number {
  let node = ctx.nodes.filter((n) => n.kind === "entrada").at(-1)!;
  let gain = 1;
  while (node.kind !== "stream") {
    if (node.kind === "ganho") gain *= node.gain.value;
    if (node.kind === "compressor") gain *= makeup(node);
    expect(node.to).toHaveLength(1);
    node = node.to[0];
  }
  return gain;
}

beforeEach(() => void vi.stubGlobal("AudioContext", FakeAudioContext));

it("a conta do compressor bate com o medido no Edge (1,305 vezes)", () => {
  const node = new FakeNode("compressor");
  [node.threshold.value, node.knee.value, node.ratio.value] = [-6, 6, 20];
  expect(makeup(node)).toBeCloseTo(1.305, 2);
});

it("100% não muda o volume de quem fala, e os outros volumes são o que dizem", async () => {
  const { createPlayback } = await import("./playback");
  const playback = createPlayback(new FakeStream(new FakeTrack("ana")) as unknown as MediaStream);
  const ctx = FakeAudioContext.all.at(-1)!;
  for (const volume of [1, 0.5, 4, 0]) {
    playback.setVolume(volume);
    expect(Math.abs(gainOf(ctx) - volume)).toBeLessThanOrEqual(0.01 * volume);
  }
});

describe("routeTo", () => {
  const element = (fails = false) => {
    const el = {
      sinkId: "",
      calls: [] as string[],
      async setSinkId(id: string) {
        el.calls.push(id);
        await Promise.resolve();
        if (fails) throw new Error("sumiu");
        el.sinkId = id;
      },
    };
    return el;
  };
  const route = async (el: object, id: string | null) => (await import("./playback")).routeTo(el as HTMLMediaElement, id);

  it("ir e voltar rápido termina no último pedido", async () => {
    const el = element();
    await Promise.all([route(el, "caixa"), route(el, null)]);
    expect([el.calls, el.sinkId]).toEqual([["caixa", ""], ""]);
    await route(el, null);
    expect(el.calls).toHaveLength(2);
  });

  it("falhou: fica onde estava, e o próximo pedido tenta de novo", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    const el = element(true);
    await route(el, "caixa");
    await route(el, "caixa");
    expect(el.calls).toEqual(["caixa", "caixa"]);
  });
});
