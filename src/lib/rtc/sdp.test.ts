import { describe, expect, it } from "vitest";

import { askStereo, audioMids, originOf } from "./sdp";

const lines = (...all: string[]) => all.join("\r\n") + "\r\n";

/** Uma descrição como a do Chromium: voz, tela e som da tela. */
const SDP = lines(
  "v=0",
  "o=- 4611731400430051336 2 IN IP4 127.0.0.1",
  "s=-",
  "a=group:BUNDLE 0 1 2",
  "m=audio 9 UDP/TLS/RTP/SAVPF 111 63",
  "a=mid:0",
  "a=msid:voz trilha-voz",
  "a=rtpmap:111 opus/48000/2",
  "a=fmtp:111 minptime=10;useinbandfec=1",
  "a=rtpmap:63 red/48000/2",
  "a=fmtp:63 111/111",
  "m=video 9 UDP/TLS/RTP/SAVPF 96",
  "a=mid:1",
  "a=msid:tela trilha-tela",
  "a=rtpmap:96 VP8/90000",
  "m=audio 9 UDP/TLS/RTP/SAVPF 111",
  "a=mid:2",
  "a=msid:tela trilha-som",
  "a=rtpmap:111 opus/48000/2",
  "a=fmtp:111 minptime=10;useinbandfec=1",
);

describe("originOf", () => {
  it("identifica a conexão, sem mudar com a versão da descrição", () => {
    expect(originOf(SDP)).toBe("4611731400430051336");
    expect(originOf(SDP.replace("336 2 IN", "336 7 IN"))).toBe(originOf(SDP));
  });

  it("não inventa nada sem descrição", () => {
    expect(originOf("")).toBeNull();
  });
});

describe("audioMids", () => {
  it("acha só o som do stream pedido, sem a imagem dele nem a voz", () => {
    expect([...audioMids(SDP, (id) => id === "tela")]).toEqual(["2"]);
  });

  it("não acha nada em descrição vazia", () => {
    expect(audioMids("", () => true).size).toBe(0);
  });
});

describe("askStereo", () => {
  const changed = askStereo(SDP, new Set(["2"]));

  it("pede estéreo só na seção escolhida", () => {
    const [, voice, , sound] = changed.split(/(?=^m=)/m);
    expect(sound).toContain("a=fmtp:111 minptime=10;useinbandfec=1;stereo=1;sprop-stereo=1\r\n");
    expect(voice).not.toContain("stereo");
  });

  it("mexe numa linha só e mantém os fins de linha", () => {
    const before = SDP.split("\r\n");
    const after = changed.split("\r\n");
    expect(after).toHaveLength(before.length);
    expect(after.filter((line, i) => line !== before[i])).toHaveLength(1);
    expect(changed.replace(/\r\n/g, "")).not.toMatch(/[\r\n]/);
  });

  it("aplicar duas vezes dá no mesmo", () => {
    expect(askStereo(changed, new Set(["2"]))).toBe(changed);
  });
});
