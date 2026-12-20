import { beforeEach, describe, expect, it, vi } from "vitest";

const rust = vi.hoisted(() => ({
  calls: [] as [string, string | null][],
  answer: async (): Promise<boolean> => true,
}));
vi.mock("../api", () => ({
  commands: {
    soundPlay: (which: string, speaker: string | null) => {
      rust.calls.push([which, speaker]);
      return rust.answer();
    },
  },
}));

import { playChannelSound, playTestSound } from "./speaker";

const devices = [
  { kind: "audioinput", deviceId: "fone", label: "Microfone do fone" },
  { kind: "audiooutput", deviceId: "fone", label: "Fone (046d:0a66)" },
];

beforeEach(() => {
  rust.calls = [];
  rust.answer = async () => true;
  vi.stubGlobal("navigator", { mediaDevices: { enumerateDevices: async () => devices } });
  for (const level of ["info", "warn"] as const) vi.spyOn(console, level).mockImplementation(() => {});
});

describe("aviso do canal", () => {
  it("vai pelo Rust, com o nome da saída escolhida e não o id do navegador", async () => {
    await playChannelSound("fone", "entrou");
    await playChannelSound(null, "saiu");
    expect(rust.calls).toEqual([["entrou", "Fone (046d:0a66)"], ["saiu", null]]);
  });

  it("toca na padrão se a saída escolhida sumiu", async () => {
    await playChannelSound("sumiu", "saiu");
    expect(rust.calls).toEqual([["saiu", null]]);
  });

  it("nunca dá erro, e diz no log quando não saiu", async () => {
    rust.answer = async () => Promise.reject("sem saída de som");
    await playChannelSound(null, "entrou");
    expect(console.warn).toHaveBeenCalled();
    rust.answer = async () => false;
    await playChannelSound(null, "entrou");
    expect(console.info).toHaveBeenLastCalledWith("[som] aviso cortado ou mudo: entrou");
  });

  it("só termina quando o aviso que veio depois também termina", async () => {
    const ends: ((heard: boolean) => void)[] = [];
    rust.answer = () => new Promise((done) => ends.push(done));
    let done = false;
    void playChannelSound(null, "entrou").then(() => (done = true));
    void playChannelSound(null, "saiu");
    await vi.waitFor(() => expect(ends).toHaveLength(2));
    ends[0](false);
    await new Promise((r) => setTimeout(r));
    expect(done).toBe(false);
    ends[1](true);
    await vi.waitFor(() => expect(done).toBe(true));
  });
});

describe("teste de som", () => {
  it("toca na saída escolhida e dá erro se ela sumiu, falhou ou está muda", async () => {
    await playTestSound("fone");
    expect(rust.calls).toEqual([["teste", "Fone (046d:0a66)"]]);
    await expect(playTestSound("sumiu")).rejects.toThrow();
    rust.answer = async () => false;
    await expect(playTestSound(null)).rejects.toThrow();
  });
});
