/** Quando a tela vai com som, quando não vai, e por quê (ADR 0012). */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const owned = vi.hoisted(() => ({ ask: vi.fn(async (_: number) => false) }));
vi.mock("../api", () => ({ commands: { windowHasAppSound: owned.ask } }));

/** O som pelo Rust. No começo de cada teste ele não funciona, e vale o do WebView2. */
const rust = vi.hoisted(() => ({ open: vi.fn(), close: vi.fn() }));
vi.mock("./screenSound", () => ({ openScreenSound: rust.open }));

import { changedMind, getScreen, SCREEN_PRESETS, stopStream } from "./media";

type Sound = { restrictOwnAudio?: boolean } | null;
function picker(surface: string, label: string, sound: Sound, supported = true, platformVersion?: string) {
  const audio = sound && { getSettings: () => sound, stop: vi.fn(), contentHint: "" };
  const tracks: unknown[] = audio ? [audio] : [];
  const video = { label, contentHint: "", readyState: "live", stop: vi.fn(), getSettings: () => ({ displaySurface: surface }) };
  vi.stubGlobal("navigator", {
    userAgentData: platformVersion && { getHighEntropyValues: async () => ({ platformVersion }) },
    mediaDevices: {
      getSupportedConstraints: () => ({ restrictOwnAudio: supported }),
      getDisplayMedia: async () => ({
        getVideoTracks: () => [video],
        getAudioTracks: () => tracks,
        getTracks: () => [video, ...tracks],
        addTrack: (track: unknown) => tracks.push(track),
        removeTrack: () => tracks.pop(),
      }),
    },
  });
  return Object.assign(audio ?? {}, { stop: audio?.stop ?? vi.fn(), video });
}
const share = async () => {
  const { stream, silence } = await getScreen(SCREEN_PRESETS.media);
  return [stream.getAudioTracks().length, silence];
};
const rustWorks = () => {
  const track = { stop: vi.fn(), contentHint: "" };
  rust.open.mockResolvedValue({ track, close: rust.close });
  return track;
};
beforeEach(() => {
  vi.spyOn(console, "info").mockImplementation(() => {});
  vi.spyOn(console, "warn").mockImplementation(() => {});
  rust.open.mockReset().mockRejectedValue("este PC não sabe");
  rust.close.mockReset();
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  owned.ask.mockReset().mockResolvedValue(false);
});

it("tela inteira com o som do app fora: vai com som", async () => {
  picker("monitor", "screen:0:0", { restrictOwnAudio: true });
  expect(await share()).toEqual([1, null]);
});

it.each([
  ["monitor", "screen:0:0", { restrictOwnAudio: false }],
  ["monitor", "screen:0:0", {}],
  ["window", "window:77:0", { restrictOwnAudio: false }],
  ["window", "window:77:0", {}],
])("%s %s sem confirmar a proteção (%o): cala e diz", async (surface, label, sound) => {
  const audio = picker(surface, label, sound);
  expect(await share()).toEqual([0, "protegido"]);
  expect(audio.stop).toHaveBeenCalled();
});

it("sem som: diz se foi a pessoa ou o WebView2", async () => {
  picker("monitor", "screen:0:0", null);
  expect(await share()).toEqual([0, "nao-marcado"]);
  picker("monitor", "screen:0:0", null, false);
  expect(await share()).toEqual([0, "sem-suporte"]);
  picker("window", "window:77:0", null, false);
  expect(await share()).toEqual([0, "nao-marcado"]);
});

it("janela: só com som se ele não trouxer o do app", async () => {
  picker("window", "window:1234:0", { restrictOwnAudio: true });
  expect(await share()).toEqual([1, null]);
  expect(owned.ask).toHaveBeenCalledWith(1234);
  owned.ask.mockResolvedValue(true);
  picker("window", "window:1234:0", { restrictOwnAudio: true });
  expect(await share()).toEqual([0, "janela-do-app"]);
});

it("no Windows 10, se o som não pôde ir, diz que é ele em vez de mandar escolher uma janela", async () => {
  picker("monitor", "screen:0:0", null, false, "10.0.0");
  expect(await share()).toEqual([0, "windows-10"]);
  // Quem não ligou a opção só precisa ligar: pelo Rust o som pode funcionar.
  picker("window", "window:77:0", null, true, "10.0.0");
  expect(await share()).toEqual([0, "nao-marcado"]);
  expect(rust.open).not.toHaveBeenCalled();
  // O caso da v0.1.2: a janela vinha com o som do PC inteiro, e cada um se ouvia de volta.
  for (const [surface, label] of [["monitor", "screen:0:0"], ["window", "window:77:0"]]) {
    const audio = picker(surface, label, { restrictOwnAudio: false }, true, "10.0.0");
    expect(await share()).toEqual([0, "windows-10"]);
    expect(audio.stop).toHaveBeenCalled();
  }
  picker("window", "window:77:0", null, true, "15.0.0");
  expect(await share()).toEqual([0, "nao-marcado"]);
});

it("sem saber de quem é a janela, vai com som", async () => {
  picker("window", "outro nome", { restrictOwnAudio: true });
  expect(await share()).toEqual([1, null]);
  owned.ask.mockRejectedValue("sem comando");
  picker("window", "window:1:0", { restrictOwnAudio: true });
  expect(await share()).toEqual([1, null]);
});

describe("som capturado pelo Rust", () => {
  it.each([
    ["monitor", "screen:0:0", null],
    ["window", "window:77:0", 77],
  ])("%s %s: entra no lugar do som do WebView2", async (surface, label, window) => {
    const track = rustWorks();
    const browser = picker(surface, label, { restrictOwnAudio: true });
    const { stream, silence } = await getScreen(SCREEN_PRESETS.media);
    expect(silence).toBeNull();
    expect(stream.getAudioTracks()).toEqual([track]);
    expect(track.contentHint).toBe("music");
    expect(browser.stop).toHaveBeenCalled();
    expect(rust.open).toHaveBeenCalledExactlyOnceWith(window);
  });

  it("funciona no Windows 10, onde o WebView2 não separava o som", async () => {
    rustWorks();
    for (const [surface, label] of [["monitor", "screen:0:0"], ["window", "window:77:0"]]) {
      picker(surface, label, { restrictOwnAudio: false }, true, "10.0.0");
      expect(await share()).toEqual([1, null]);
    }
  });

  it("não captura se a pessoa não ligou a opção, nem a janela que leva o som do app", async () => {
    rustWorks();
    picker("monitor", "screen:0:0", null);
    expect(await share()).toEqual([0, "nao-marcado"]);
    // WebView2 antigo: a opção nem apareceu, então ninguém escolheu mandar.
    picker("monitor", "screen:0:0", null, false);
    expect(await share()).toEqual([0, "sem-suporte"]);
    owned.ask.mockResolvedValue(true);
    const browser = picker("window", "window:77:0", { restrictOwnAudio: true });
    expect(await share()).toEqual([0, "janela-do-app"]);
    expect(browser.stop).toHaveBeenCalled();
    expect(rust.open).not.toHaveBeenCalled();
  });

  it("o Rust viu que a janela leva o som do app: cala, sem tentar pelo WebView2", async () => {
    rust.open.mockRejectedValue("janela-do-app");
    picker("window", "window:77:0", { restrictOwnAudio: true });
    expect(await share()).toEqual([0, "janela-do-app"]);
  });

  it("janela sem número: fica o som do WebView2", async () => {
    rustWorks();
    picker("window", "outro nome", { restrictOwnAudio: true });
    expect(await share()).toEqual([1, null]);
    expect(rust.open).not.toHaveBeenCalled();
  });

  it("parar o stream encerra a captura, uma vez só", async () => {
    rustWorks();
    picker("monitor", "screen:0:0", { restrictOwnAudio: true });
    const { stream } = await getScreen(SCREEN_PRESETS.media);
    expect(rust.close).not.toHaveBeenCalled();
    stopStream(stream);
    stopStream(stream);
    expect(rust.close).toHaveBeenCalledTimes(1);
  });

  it("a pessoa parou enquanto o som abria: fecha tudo e falha", async () => {
    rustWorks();
    const { video } = picker("monitor", "screen:0:0", { restrictOwnAudio: true });
    video.readyState = "ended";
    await expect(share()).rejects.toThrow("a tela parou");
    expect(rust.close).toHaveBeenCalledTimes(1);
  });

  it("o Rust não responde: segue com o WebView2 e fecha o que chegar depois", async () => {
    vi.useFakeTimers();
    let arrive = (_: unknown) => {};
    rust.open.mockReturnValue(new Promise((r) => (arrive = r)));
    picker("monitor", "screen:0:0", { restrictOwnAudio: true });
    const sharing = share();
    await vi.advanceTimersByTimeAsync(5000);
    expect(await sharing).toEqual([1, null]);
    arrive({ track: {}, close: rust.close });
    await vi.advanceTimersByTimeAsync(0);
    expect(rust.close).toHaveBeenCalledTimes(1);
  });
});

it("só cala quando foi a pessoa que desistiu", () => {
  const e = (message: string, name: string) => changedMind(new DOMException(message, name));
  expect(e("Permission denied by user", "NotAllowedError")).toBe(true);
  expect(e("Permission denied by system", "NotAllowedError")).toBe(false);
  expect(e("Could not start video source", "NotReadableError")).toBe(false);
  expect(changedMind(new Error("outra coisa"))).toBe(false);
});
