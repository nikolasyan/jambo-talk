import { expect, it } from "vitest";

import type { LinkNumbers } from "./metrics";
import { describeNumbers } from "./numbersText";

const LINK: LinkNumbers = {
  state: "connected",
  path: "srflx",
  rttMs: 30,
  lossPct: 0,
  jitterMs: 4,
  voiceDb: -28,
  screenDb: null,
  upKbps: 40,
  downKbps: 2480,
  in: [],
  out: [],
};
const text = (change: Partial<LinkNumbers>) =>
  Object.fromEntries(describeNumbers({ ...LINK, ...change }).map((r) => [r.label, r.text]));

it("só voz: conexão e volume", () => {
  expect(text({})).toEqual({
    Conexão: "direto, pela internet · recebe 2,5 Mbps · envia 40 kbps",
    Voz: "volume de -28 dB · variação de 4 ms",
  });
});

it("a primeira medida, ainda sem contas, não mostra null", () => {
  const first = { upKbps: null, downKbps: null, voiceDb: null, jitterMs: null, path: null };
  expect(describeNumbers({ ...LINK, ...first })).toEqual([]);
  expect(describeNumbers({ ...LINK, state: "failed" })).toEqual([]);
});

it("diz quando o som da tela já chega baixo ou em silêncio", () => {
  expect(text({ screenDb: -52 })["Som da tela"]).toBe("volume de -52 dB · já chega baixo");
  expect(text({ screenDb: -20 })["Som da tela"]).toBe("volume de -20 dB");
  expect(text({ screenDb: -100 })["Som da tela"]).toBe("em silêncio");
});

it("vídeo que trava e o que segura a qualidade", () => {
  const rows = text({
    in: [{ what: "screen", kbps: 900, fps: 29.6, size: "1280x720", freezes: 1, frozenSecs: 1.5, dropped: 0 }],
    out: [{ what: "cam", kbps: 300, fps: 15, size: "640x360", limitedBy: "cpu", encoder: null }],
  });
  expect(rows["Tela que chega"]).toBe("1280 × 720 · 30 quadros/s · 900 kbps · travou 1,5 s");
  expect(rows["Sua câmera"]).toBe("640 × 360 · 15 quadros/s · 300 kbps · qualidade reduzida: processador no limite");
});
