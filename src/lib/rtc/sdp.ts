/**
 * Leitura e ajuste da descrição da conexão (SDP). O ajuste é pra receber o som
 * de uma tela em estéreo. Por padrão o WebRTC manda o Opus em mono, e quem decide é o lado
 * que recebe: ele precisa pedir `stereo=1` na seção daquele som.
 */

/** Seções de uma descrição: a primeira é o cabeçalho, as outras são trilhas. */
function sections(sdp: string): string[] {
  return sdp.split(/(?=^m=)/m);
}

const midOf = (section: string) => /^a=mid:(\S+)/m.exec(section)?.[1] ?? null;

/** De que conexão é essa descrição: o número muda a cada `RTCPeerConnection`. */
export function originOf(sdp: string): string | null {
  return /^o=\S+ (\S+)/m.exec(sdp)?.[1] ?? null;
}

/** Quais seções de som do outro lado pertencem a um stream que passa no teste. */
export function audioMids(sdp: string, belongs: (streamId: string) => boolean): Set<string> {
  const mids = new Set<string>();
  for (const section of sections(sdp)) {
    if (!section.startsWith("m=audio")) continue;
    const mid = midOf(section);
    const stream = /^a=msid:(\S+)/m.exec(section)?.[1];
    if (mid !== null && stream && belongs(stream)) mids.add(mid);
  }
  return mids;
}

/** Pede estéreo no Opus só nas seções escolhidas. O resto fica igual. */
export function askStereo(sdp: string, mids: Set<string>): string {
  return sections(sdp)
    .map((section) => {
      const mid = midOf(section);
      if (mid === null || !mids.has(mid)) return section;
      const opus = /^a=rtpmap:(\d+) opus\//im.exec(section)?.[1];
      if (!opus) return section;
      return section.replace(new RegExp(`^a=fmtp:${opus} (.*?)(\\r?)$`, "m"), (line, params, cr) =>
        /(^|;)\s*stereo=/.test(params) ? line : `a=fmtp:${opus} ${params};stereo=1;sprop-stereo=1${cr}`,
      );
    })
    .join("");
}
