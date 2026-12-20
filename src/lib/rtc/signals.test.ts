import { describe, expect, it } from "vitest";

import { MAX_PEOPLE, MAX_PER_PERSON, SignalInbox, WAIT_MS, type SignalMessage } from "./signals";

const offer = (origin: number, version = 2): SignalMessage => ({
  description: { type: "offer", sdp: `v=0\r\no=- ${origin} ${version} IN IP4 127.0.0.1\r\n` },
});
const candidate = (name: string): SignalMessage => ({ candidate: { candidate: name } });
const names = (all: SignalMessage[]) => all.map((m) => m.candidate?.candidate ?? m.description?.sdp?.match(/o=- (\d+ \d+)/)?.[1] ?? "?");

describe("SignalInbox", () => {
  it("entrega uma vez só, na ordem, e cada pessoa na sua", () => {
    const box = new SignalInbox();
    box.put("ana", { media: { s1: "audio" } }, 0);
    box.put("ana", offer(1), 1);
    box.put("bia", offer(9), 2);
    box.put("ana", candidate("a"), 3);
    const got = box.take("ana", 4);
    expect(got[0].media).toEqual({ s1: "audio" });
    expect(names(got.slice(1))).toEqual(["1 2", "a"]);
    expect(box.take("ana", 5)).toEqual([]);
    expect(box.take("bia", 5)).toHaveLength(1);
  });

  it("vence: quem não veio pro canal não deixa nada", () => {
    const box = new SignalInbox();
    box.put("ana", offer(1), 0);
    box.put("ana", candidate("a"), WAIT_MS - 1);
    expect(names(box.take("ana", WAIT_MS))).toEqual(["a"]);
  });

  it("oferta repetida da mesma conexão troca a antiga e mantém os candidatos", () => {
    const box = new SignalInbox();
    for (const m of [offer(1, 2), candidate("a"), offer(1, 3)]) box.put("ana", m, 0);
    expect(names(box.take("ana", 1))).toEqual(["a", "1 3"]);
  });

  it("a pessoa recomeçou: nada da conexão anterior sobra", () => {
    const box = new SignalInbox();
    for (const m of [offer(1), candidate("velho"), offer(2), candidate("novo")]) box.put("ana", m, 0);
    expect(names(box.take("ana", 1))).toEqual(["2 2", "novo"]);
  });

  it("não guarda resposta, recomeço nem jambo", () => {
    const box = new SignalInbox();
    box.put("ana", { description: { type: "answer", sdp: "v=0" } }, 0);
    box.put("ana", { reset: "fazer" }, 0);
    box.put("ana", { jambo: { at: "bia", kind: "cam", x: 0, y: 0 } }, 0);
    expect(box.take("ana", 1)).toEqual([]);
  });

  it("não guarda a oferta atrasada de uma conexão que já fechou", () => {
    const box = new SignalInbox();
    box.closing("ana", offer(1).description!.sdp!);
    box.put("ana", offer(1, 5), 0);
    expect(box.take("ana", 1)).toEqual([]);
    box.put("ana", offer(2), 2);
    expect(box.take("ana", 3)).toHaveLength(1);
  });

  it("uma enxurrada de candidatos não derruba a oferta nem passa do teto", () => {
    const box = new SignalInbox();
    box.put("ana", offer(1), 0);
    for (let i = 0; i < 500; i++) box.put("ana", candidate(`c${i}`), 1);
    const got = names(box.take("ana", 2));
    expect(got).toHaveLength(MAX_PER_PERSON);
    expect(got[0]).toBe("1 2");
    expect(got.at(-1)).toBe("c499");
  });

  it("gente demais: sai quem falou há mais tempo", () => {
    const box = new SignalInbox();
    for (let i = 0; i <= MAX_PEOPLE; i++) box.put(`p${i}`, offer(i), i);
    expect(box.take("p0", 20)).toEqual([]);
    expect(box.take("p1", 20)).toHaveLength(1);
    expect(box.take(`p${MAX_PEOPLE}`, 20)).toHaveLength(1);
  });
});
