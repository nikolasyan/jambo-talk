import { describe, expect, it } from "vitest";

import { whoIsHere, type Here } from "./whoIsHere";

type Person = Parameters<typeof whoIsHere>[0][number];
const ME: Person = { id: "eu", isMe: true, online: true, channel: "geral" };
const inside = (id: string): Person => ({ id, isMe: false, online: true, channel: "geral" });
const offline = (id: string): Person => ({ id, isMe: false, online: false, channel: null });
const elsewhere = (id: string, channel: string | null): Person => ({ id, isMe: false, online: true, channel });

/** Passa as listas uma a uma, como a presença faria. */
function follow(steps: { members: Person[]; voice?: string[] }[]): Here {
  let here: Here | null = null;
  for (const { members, voice = [] } of steps) {
    here = whoIsHere(members, "geral", here, (id) => voice.includes(id));
  }
  return here!;
}
const ids = (here: Here) => [...here.ids];

describe("whoIsHere", () => {
  it("não conta você", () => {
    expect(ids(follow([{ members: [ME, inside("ana")] }]))).toEqual(["ana"]);
  });

  it("offline com a voz de pé fica, lista após lista", () => {
    const here = follow([
      { members: [inside("ana")] },
      { members: [offline("ana")], voice: ["ana"] },
      { members: [offline("ana")], voice: ["ana"] },
    ]);
    expect(ids(here)).toEqual(["ana"]);
    expect(here.held.has("ana")).toBe(true);
  });

  it("offline e sem voz sai", () => {
    const here = follow([{ members: [inside("ana")] }, { members: [offline("ana")] }]);
    expect(ids(here)).toEqual([]);
  });

  it("todos offline de uma vez: fica só quem eu ainda ouço", () => {
    const here = follow([
      { members: [inside("ana"), inside("bia"), inside("caio")] },
      { members: [offline("ana"), offline("bia"), offline("caio")], voice: ["ana", "caio"] },
    ]);
    expect(ids(here)).toEqual(["ana", "caio"]);
  });

  it.each([["outro canal", "jogos"], ["sem canal", null]])("online em %s saiu, mesmo com a voz de pé", (_, at) => {
    const here = follow([
      { members: [inside("ana")] },
      { members: [elsewhere("ana", at)], voice: ["ana"] },
    ]);
    expect(ids(here)).toEqual([]);
  });

  it.each([["em outro canal", "jogos"], ["sem canal", null]])("segurado que reaparece %s saiu", (_, at) => {
    const here = follow([
      { members: [inside("ana")] },
      { members: [offline("ana")], voice: ["ana"] },
      { members: [elsewhere("ana", at)], voice: ["ana"] },
    ]);
    expect(ids(here)).toEqual([]);
  });

  it("voltou de vez: deixa de ser segurado", () => {
    const here = follow([
      { members: [inside("ana")] },
      { members: [offline("ana")], voice: ["ana"] },
      { members: [inside("ana")], voice: ["ana"] },
    ]);
    expect(ids(here)).toEqual(["ana"]);
    expect(here.held.size).toBe(0);
  });

  it("não segura quem nunca esteve no canal, nem quem sumiu da lista", () => {
    expect(ids(follow([{ members: [offline("ana")], voice: ["ana"] }]))).toEqual([]);
    const gone = [{ members: [inside("ana")] }, { members: [ME], voice: ["ana"] }];
    expect(ids(follow(gone))).toEqual([]);
  });

  it("quem já saiu não volta só por estar offline com a voz ainda fechando", () => {
    const here = follow([
      { members: [inside("ana")] },
      { members: [elsewhere("ana", null)], voice: ["ana"] },
      { members: [offline("ana")], voice: ["ana"] },
    ]);
    expect(ids(here)).toEqual([]);
  });
});
