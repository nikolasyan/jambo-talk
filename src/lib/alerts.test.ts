/** Nenhum erro sem aviso: o que houve, por quê e o que fazer. */
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { alerts } from "./alerts.svelte";
import { PROBLEMS, type ProblemId } from "./problems";

const ids = Object.keys(PROBLEMS) as ProblemId[];

beforeEach(() => void vi.useFakeTimers());
afterEach(() => {
  ids.forEach((id) => alerts.solved(id));
  vi.useRealTimers();
});

it.each(ids)("%s diz o que houve, por quê e o que fazer", (id) => {
  const { title, why, fix, report } = PROBLEMS[id];
  expect(title).toMatch(/[^.]$/);
  for (const text of [why, fix]) expect(text).toMatch(/^[A-Z].*\.$/);
  // Quem manda exportar tem que ter o botão.
  if (/exporte/.test(fix)) expect(report).toBe(true);
});

it("não repete o que já está na tela, e o mais novo vem primeiro", () => {
  for (const id of ["screen", "noise", "screen"] as const) alerts.show(id);
  expect(alerts.list).toEqual(["noise", "screen"]);
  alerts.close("noise");
  expect(alerts.list).toEqual(["screen"]);
});

it("fechado, o que se repete sozinho dá um tempo; o que foi um clique volta na hora", () => {
  for (const id of ["sounds", "screen"] as const) {
    alerts.show(id);
    alerts.close(id);
    alerts.show(id);
  }
  expect(alerts.list).toEqual(["screen"]);
  vi.advanceTimersByTime(11 * 60_000);
  alerts.show("sounds");
  expect(alerts.list).toEqual(["sounds", "screen"]);
});

it("resolveu e falhou de novo: avisa de novo", () => {
  alerts.show("state_unsent");
  alerts.solved("state_unsent");
  expect(alerts.list).toEqual([]);
  alerts.show("state_unsent");
  expect(alerts.list).toEqual(["state_unsent"]);
});
