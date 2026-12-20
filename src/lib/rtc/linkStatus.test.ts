import { describe, expect, it } from "vitest";

import { describeLink, duration, type LinkSample } from "./linkStatus";

const GOOD: LinkSample = {
  state: "connected",
  answered: true,
  attempts: 0,
  secs: 90,
  rttMs: 30,
  loss: 0,
  silentSecs: 0,
};
const link = (change: Partial<LinkSample>) => describeLink({ ...GOOD, ...change });

describe("describeLink", () => {
  it("conexão boa não oferece tentar de novo", () => {
    expect(link({})).toMatchObject({ tone: "good", canRetry: false });
  });

  it("sem medida ainda não é conexão ruim", () => {
    expect(link({ rttMs: null, loss: null }).tone).toBe("good");
    expect(link({ rttMs: null, loss: null }).detail).not.toContain("null");
  });

  it("a perda pesa mesmo com atraso baixo, e o atraso mesmo sem perda", () => {
    expect(link({ loss: 0.2 })).toMatchObject({ tone: "bad", canRetry: true });
    expect(link({ rttMs: 600 })).toMatchObject({ tone: "bad", canRetry: true });
    expect(link({ loss: 0.05 }).tone).toBe("warn");
  });

  it("conectado sem receber som é problema, por melhor que seja o atraso", () => {
    expect(link({ silentSecs: 12 })).toMatchObject({ tone: "bad", canRetry: true });
  });

  it("os primeiros segundos conectando não assustam", () => {
    expect(link({ state: "connecting", secs: 3 })).toMatchObject({ tone: "warn", canRetry: false });
  });

  it("depois de tentar, o motivo muda se o outro lado respondeu ou não", () => {
    const stuck = { state: "connecting", attempts: 2, secs: 25 } as const;
    const answered = link({ ...stuck, answered: true });
    const silent = link({ ...stuck, answered: false });
    expect(answered).toMatchObject({ tone: "bad", canRetry: true });
    expect(answered.detail).not.toBe(silent.detail);
  });
});

it("duration nunca mostra zero nem 60 minutos", () => {
  expect([0, 59, 60, 3599, 3600, 7260].map(duration)).toEqual(["1 s", "59 s", "1 min", "59 min", "1 h 0 min", "2 h 1 min"]);
});
