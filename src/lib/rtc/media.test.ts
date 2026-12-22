/** Quando a tela vai com som, quando não vai, e por quê (ADR 0012). */
import { afterEach, expect, it, vi } from "vitest";

const owned = vi.hoisted(() => ({ ask: vi.fn(async (_: number) => false) }));
vi.mock("../api", () => ({ commands: { windowHasAppSound: owned.ask } }));

import { getScreen, SCREEN_PRESETS } from "./media";

type Sound = { restrictOwnAudio?: boolean } | null;
function picker(surface: string, label: string, sound: Sound, supported = true, platformVersion?: string) {
  const audio = sound && { getSettings: () => sound, stop: vi.fn(), contentHint: "" };
  const tracks = audio ? [audio] : [];
  const video = { label, contentHint: "", getSettings: () => ({ displaySurface: surface }) };
  vi.stubGlobal("navigator", {
    userAgentData: platformVersion && { getHighEntropyValues: async () => ({ platformVersion }) },
    mediaDevices: {
      getSupportedConstraints: () => ({ restrictOwnAudio: supported }),
      getDisplayMedia: async () => ({
        getVideoTracks: () => [video],
        getAudioTracks: () => tracks,
        removeTrack: () => tracks.pop(),
      }),
    },
  });
  vi.spyOn(console, "info").mockImplementation(() => {});
  return audio;
}
const share = async () => {
  const { stream, silence } = await getScreen(SCREEN_PRESETS.media);
  return [stream.getAudioTracks().length, silence];
};
afterEach(() => {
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
  expect(audio!.stop).toHaveBeenCalled();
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

it("no Windows 10 diz que é ele, em vez de mandar marcar a opção ou escolher uma janela", async () => {
  picker("window", "window:77:0", null, true, "10.0.0");
  expect(await share()).toEqual([0, "windows-10"]);
  // O caso da v0.1.2: a janela vinha com o som do PC inteiro, e cada um se ouvia de volta.
  for (const [surface, label] of [["monitor", "screen:0:0"], ["window", "window:77:0"]]) {
    const audio = picker(surface, label, { restrictOwnAudio: false }, true, "10.0.0");
    expect(await share()).toEqual([0, "windows-10"]);
    expect(audio!.stop).toHaveBeenCalled();
  }
  picker("window", "window:77:0", null, true, "15.0.0");
  expect(await share()).toEqual([0, "nao-marcado"]);
});

it("sem saber de quem é a janela, vai com som", async () => {
  vi.spyOn(console, "warn").mockImplementation(() => {});
  picker("window", "outro nome", { restrictOwnAudio: true });
  expect(await share()).toEqual([1, null]);
  owned.ask.mockRejectedValue("sem comando");
  picker("window", "window:1:0", { restrictOwnAudio: true });
  expect(await share()).toEqual([1, null]);
});
