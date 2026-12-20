import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { FakeAudioContext, FakeStream, FakeTrack } from "./fakeAudio";

vi.mock("@sapphi-red/web-noise-suppressor", () => ({}));

import { MicPipeline } from "./audio";

const OPTIONS = { suppress: false, volume: 1, gate: null };
let devices: FakeTrack[] = [];
/** Responde aos pedidos de microfone quando o teste mandar. */
let answer: (() => void)[] = [];
const settle = () => new Promise((done) => setTimeout(done, 0));

beforeEach(() => {
  devices = [];
  answer = [];
  vi.stubGlobal("AudioContext", FakeAudioContext);
  vi.stubGlobal("navigator", {
    mediaDevices: {
      getUserMedia: () =>
        new Promise((done) =>
          answer.push(() => {
            const track = new FakeTrack(`mic ${devices.length + 1}`);
            devices.push(track);
            done(new FakeStream(track));
          }),
        ),
    },
  });
});
afterEach(() => vi.unstubAllGlobals());

async function opened() {
  const pipe = MicPipeline.silent(OPTIONS);
  const opening = pipe.setDevice(null);
  answer.shift()!();
  expect(await opening).toBe(true);
  return pipe;
}
const states = () => devices.map((d) => d.readyState);

it("fechar para o microfone e a trilha que ia pras conexões", async () => {
  const pipe = await opened();
  const sent = pipe.stream.getAudioTracks()[0];
  expect([states(), sent.readyState, pipe.isOpen]).toEqual([["live"], "live", true]);
  pipe.close();
  expect([states(), sent.readyState, pipe.isOpen]).toEqual([["ended"], "ended", false]);
});

it("microfone que abre depois de fechar é parado na hora", async () => {
  const pipe = MicPipeline.silent(OPTIONS);
  const opening = pipe.setDevice(null);
  pipe.close();
  answer.shift()!();
  expect(await opening).toBe(false);
  expect(states()).toEqual(["ended"]);
});

it("dois pedidos cruzados: vale o último, chegue como chegar", async () => {
  const pipe = MicPipeline.silent(OPTIONS);
  const [first, second] = [pipe.setDevice("um"), pipe.setDevice("dois")];
  answer[1]();
  expect(await second).toBe(true);
  answer[0]();
  expect(await first).toBe(false);
  expect(states()).toEqual(["live", "ended"]); // Na ordem em que abriram.
  expect([pipe.label, pipe.asked]).toEqual(["mic 1", "dois"]);
});

it("trocar de microfone para o de antes e mantém a mesma trilha de saída", async () => {
  const pipe = await opened();
  const sent = pipe.stream.getAudioTracks()[0];
  const swap = pipe.setDevice("outro");
  expect(states()).toEqual(["live"]);
  answer.shift()!();
  await swap;
  expect(states()).toEqual(["ended", "live"]);
  expect([pipe.stream.getAudioTracks()[0], sent.readyState]).toEqual([sent, "live"]);
});

it("avisa quando desconectam o que está em uso, e só ele", async () => {
  const pipe = await opened();
  const lost: string[] = [];
  pipe.onLost = (label) => lost.push(label);
  const swap = pipe.setDevice("outro");
  answer.shift()!();
  await swap;
  devices[0].unplug();
  expect(lost).toEqual([]);
  devices[1].unplug();
  await settle();
  expect([lost, pipe.isOpen]).toEqual([["mic 2"], false]);
});
