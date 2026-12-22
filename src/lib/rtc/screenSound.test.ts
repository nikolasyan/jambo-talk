/** Abrir e fechar o som do Rust, sem deixar nada pra trás. */
import { afterEach, beforeEach, expect, it, vi } from "vitest";

const rust = vi.hoisted(() => ({ start: vi.fn(), stop: vi.fn() }));
vi.mock("../api", () => ({ commands: { screenSoundStart: rust.start, screenSoundStop: rust.stop } }));

import { openScreenSound } from "./screenSound";

const track = { stop: vi.fn(), dispatchEvent: vi.fn() };
const post = vi.fn();
type Context = { options: Record<string, unknown>; close: () => void; state: string; onstatechange: () => void };
const contexts: Context[] = [];
let addModule = vi.fn();

beforeEach(() => {
  contexts.length = 0;
  addModule = vi.fn(async () => {});
  rust.start.mockReset().mockResolvedValue(undefined);
  rust.stop.mockReset().mockResolvedValue(undefined);
  vi.stubGlobal("AudioContext", class {
    audioWorklet = { addModule };
    close = vi.fn(async () => {});
    state = "running";
    onstatechange = () => {};
    constructor(public options: Record<string, unknown>) {
      contexts.push(this);
    }
    async resume() {}
  });
  vi.stubGlobal("AudioWorkletNode", class {
    port = { postMessage: post };
    connect() {}
  });
  vi.stubGlobal("MediaStreamAudioDestinationNode", class {
    stream = { getAudioTracks: () => [track] };
  });
});
afterEach(() => {
  vi.spyOn(console, "warn").mockImplementation(() => {});
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

it("entrega os pedaços pra fila e fecha uma vez só", async () => {
  const sound = await openScreenSound(77);
  const [id, window, onChunk] = rust.start.mock.calls[0];
  expect([window, sound.track]).toEqual([77, track]);
  expect(contexts[0].options).toEqual({ sampleRate: 48_000 });
  const pcm = new ArrayBuffer(8);
  onChunk(pcm);
  expect(post).toHaveBeenCalledExactlyOnceWith(pcm, [pcm]);
  sound.close();
  sound.close();
  onChunk(pcm);
  expect(rust.stop).toHaveBeenCalledExactlyOnceWith(id);
  expect(contexts[0].close).toHaveBeenCalledTimes(1);
  expect(track.stop).toHaveBeenCalledTimes(1);
  expect(post).toHaveBeenCalledTimes(1);
});

it("pedaço vazio: a captura caiu, fecha tudo e avisa pela trilha", async () => {
  await openScreenSound(null);
  const onChunk = rust.start.mock.calls[0][2];
  onChunk(new ArrayBuffer(0));
  onChunk(new ArrayBuffer(0));
  expect(post).not.toHaveBeenCalled();
  expect(rust.stop).toHaveBeenCalledTimes(1);
  expect(track.dispatchEvent.mock.calls.map(([e]) => e.type)).toEqual(["ended"]);
});

it("o áudio do navegador parou: espera voltar e, se não voltar, avisa pela trilha", async () => {
  vi.useFakeTimers();
  await openScreenSound(null);
  const turn = (state: string) => {
    contexts[0].state = state;
    contexts[0].onstatechange();
  };
  turn("suspended");
  await vi.advanceTimersByTimeAsync(1000);
  turn("running");
  await vi.advanceTimersByTimeAsync(10_000);
  expect(track.dispatchEvent).not.toHaveBeenCalled();
  turn("suspended");
  await vi.advanceTimersByTimeAsync(10_000);
  expect(track.dispatchEvent.mock.calls.map(([e]) => e.type)).toEqual(["ended"]);
  expect(rust.stop).toHaveBeenCalledTimes(1);
  vi.useRealTimers();
});

it("cada captura tem um número novo", async () => {
  await openScreenSound(null);
  await openScreenSound(null);
  const [[first], [second]] = rust.start.mock.calls;
  expect(second).toBeGreaterThan(first);
});

it.each(["rust", "worklet"])("falhou no %s: desfaz tudo e avisa", async (where) => {
  if (where === "rust") rust.start.mockRejectedValue("não sei");
  else addModule.mockRejectedValue("não sei");
  await expect(openScreenSound(null)).rejects.toBe("não sei");
  expect(contexts[0].close).toHaveBeenCalledTimes(1);
  expect(rust.stop).toHaveBeenCalledTimes(1);
});
