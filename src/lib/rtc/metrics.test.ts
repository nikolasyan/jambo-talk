import { expect, it } from "vitest";

import { LinkMeter, type Stat } from "./metrics";

const naming = {
  level: (what: "audio" | "screen") => (what === "audio" ? -20 : null),
  incoming: (id: string) => ({ voz: "audio", tela: "screen" })[id] as "audio" | "screen" | undefined ?? null,
  outgoing: (mid: string) => (mid === "1" ? ("cam" as const) : null),
};
/** Uma conexão `n` medidas depois de começar, cada uma 10 s depois da outra. */
const stats = (n: number): Stat[] => [
  { id: "par", type: "candidate-pair", nominated: true, currentRoundTripTime: 0.0421, localCandidateId: "l", bytesSent: n * 125_000, bytesReceived: n * 250_000 },
  { id: "l", type: "local-candidate", candidateType: "srflx", address: "189.1.2.3" },
  { id: "a", type: "inbound-rtp", kind: "audio", trackIdentifier: "voz", packetsReceived: n * 490, packetsLost: n * 10, jitter: 0.004 },
  { id: "b", type: "inbound-rtp", kind: "audio", trackIdentifier: "outra", packetsReceived: 1, packetsLost: n * 900 },
  { id: "t", type: "inbound-rtp", kind: "video", trackIdentifier: "tela", bytesReceived: n * 125_000, framesPerSecond: 30, frameWidth: 1280, frameHeight: 720, freezeCount: n * 2, totalFreezesDuration: n * 1.5, framesDropped: n * 3 },
  { id: "c", type: "outbound-rtp", kind: "video", mid: "1", bytesSent: n * 62_500, framesPerSecond: 15, frameWidth: 640, frameHeight: 360, qualityLimitationReason: "bandwidth", encoderImplementation: "libvpx" },
  { id: "d", type: "outbound-rtp", kind: "video", mid: "9", bytesSent: n * 1000 },
];

it("conta o que aconteceu entre duas medidas, não desde o começo", () => {
  const meter = new LinkMeter();
  const first = meter.read("connected", stats(1), naming, 10_000);
  expect([first.rttMs, first.upKbps, first.lossPct, first.in, first.out]).toEqual([42, null, null, [], []]);
  expect(meter.read("connected", stats(2), naming, 20_000)).toEqual({
    state: "connected",
    path: "srflx",
    rttMs: 42,
    lossPct: 2,
    jitterMs: 4,
    voiceDb: -20,
    screenDb: null,
    upKbps: 100,
    downKbps: 200,
    in: [{ what: "screen", kbps: 100, fps: 30, size: "1280x720", freezes: 2, frozenSecs: 1.5, dropped: 3 }],
    out: [{ what: "cam", kbps: 50, fps: 15, size: "640x360", limitedBy: "bandwidth", encoder: "libvpx" }],
  });
  // Vídeo parado não aparece, e nenhum endereço passa.
  const still = meter.read("connected", stats(2), naming, 30_000);
  expect([still.in, still.out]).toEqual([[], []]);
  expect(JSON.stringify(still)).not.toContain("189");
});

it("usa o caminho em uso, não um antigo que ficou marcado", () => {
  const old: Stat = { id: "velho", type: "candidate-pair", nominated: true, currentRoundTripTime: 0.9, bytesSent: 0, bytesReceived: 0 };
  const all = (n: number) => [...stats(n), old, { id: "T", type: "transport", selectedCandidatePairId: "par" }];
  const meter = new LinkMeter();
  meter.read("connected", all(1), naming, 10_000);
  expect(meter.read("connected", all(2), naming, 20_000)).toMatchObject({ rttMs: 42, downKbps: 200, path: "srflx" });
});

it("conexão sem estatística nenhuma não quebra", () => {
  expect(new LinkMeter().read("new", [], naming, 0)).toMatchObject({ state: "new", rttMs: null, in: [], out: [] });
});
