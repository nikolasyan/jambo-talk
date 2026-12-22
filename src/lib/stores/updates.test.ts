import { afterEach, beforeEach, expect, it, vi } from "vitest";

const fake = vi.hoisted(() => ({
  checks: 0,
  /** Termina a procura e o download na hora que o teste quiser. */
  found: null as null | ((update: unknown) => void),
  downloaded: null as null | { ok: () => void; fail: (e: Error) => void },
}));

vi.mock("../api", () => ({
  updater: {
    check: () => {
      fake.checks += 1;
      return new Promise((done) => (fake.found = done));
    },
    download: () => new Promise<void>((ok, fail) => (fake.downloaded = { ok, fail })),
  },
}));

const settle = () => new Promise((done) => setTimeout(done, 0));

let updates: (typeof import("./updates.svelte"))["updates"];
beforeEach(async () => {
  vi.resetModules();
  vi.spyOn(console, "info").mockImplementation(() => {});
  fake.checks = 0;
  ({ updates } = await import("./updates.svelte"));
});
afterEach(() => vi.restoreAllMocks());

it("clicar no meio da procura automática não baixa duas vezes, e responde a quem clicou", async () => {
  void updates.checkNow();
  expect(updates.result).toBeNull();
  void updates.checkNow(true);
  expect([fake.checks, updates.result]).toEqual([1, "procurando"]);
  fake.found!({ version: "9.9.9" });
  await settle();
  expect([updates.result, updates.version]).toEqual(["baixando", "9.9.9"]);
  fake.downloaded!.ok();
  await settle();
  expect([updates.result, updates.ready]).toEqual(["pronta", true]);
  await updates.checkNow(true);
  expect([fake.checks, updates.result]).toEqual([1, "pronta"]);
});

it("download que cai avisa quem clicou, e dá pra tentar de novo", async () => {
  void updates.checkNow();
  fake.found!({ version: "9.9.9" });
  await settle();
  void updates.checkNow(true);
  expect(updates.result).toBe("baixando");
  fake.downloaded!.fail(new Error("sem internet"));
  await settle();
  expect([updates.result, updates.version]).toEqual(["falhou", null]);
  void updates.checkNow(true);
  expect(fake.checks).toBe(2);
});

it("sozinha, a procura não mostra resultado nenhum", async () => {
  void updates.checkNow();
  fake.found!(null);
  await settle();
  expect(updates.result).toBeNull();
});
