/**
 * Os números de uma conexão da chamada, pro registro de desempenho e pros detalhes
 * de Conexões: atraso, perda, taxas, volume e como está cada vídeo que vai e que vem.
 *
 * O WebRTC conta tudo desde o começo da conexão. Aqui cada medida é comparada com
 * a anterior, e o que sai é o que aconteceu no intervalo.
 */
import type { MediaKind } from "./signals";

export type VideoIn = {
  what: MediaKind;
  kbps: number | null;
  fps: number | null;
  size: string | null;
  /** Travadas e segundos travado no intervalo. */
  freezes: number;
  frozenSecs: number;
  dropped: number;
};

export type VideoOut = {
  what: MediaKind;
  kbps: number | null;
  fps: number | null;
  size: string | null;
  /** O que está segurando a qualidade: `none`, `cpu`, `bandwidth` ou `other`. */
  limitedBy: string | null;
  encoder: string | null;
};

export type LinkNumbers = {
  state: RTCPeerConnectionState;
  /** Direto entre os PCs (`host`, `srflx`, `prflx`) ou por servidor (`relay`). */
  path: string | null;
  rttMs: number | null;
  /** Da voz que chega: perda de 0 a 100 e variação do atraso. */
  lossPct: number | null;
  jitterMs: number | null;
  /** Volume com que a voz e o som da tela chegam, em dB (`levelOf`). É antes do volume
   * escolhido aqui e do que o Windows faz com o som. */
  voiceDb: number | null;
  screenDb: number | null;
  upKbps: number | null;
  downKbps: number | null;
  in: VideoIn[];
  out: VideoOut[];
};

/** O que as estatísticas não dizem: o que é cada trilha e o volume em que chega. */
export type Naming = {
  /** De quem chega, pelo id da trilha. */
  incoming: (trackId: string) => MediaKind | null;
  /** Do que sai, pelo número da linha combinada. */
  outgoing: (mid: string) => MediaKind | null;
  /** Volume em dB, ou `null` se não está tocando. */
  level: (what: "audio" | "screen") => number | null;
};

/** Só o que é usado aqui: o TypeScript ainda não conhece todos os campos. */
export type Stat = { id: string; type: string; kind?: string } & Record<string, unknown>;

const num = (v: unknown): number | null => (typeof v === "number" && Number.isFinite(v) ? v : null);
const text = (v: unknown): string | null => (typeof v === "string" && v ? v : null);
const round = (v: number, digits = 0) => Math.round(v * 10 ** digits) / 10 ** digits;

/** O caminho em uso. Depois de uma troca, o antigo continua marcado como `nominated`,
 * parado: quem sabe qual vale é o `transport`. */
export function activePair(stats: Iterable<Stat>): Stat | null {
  const all = [...stats];
  const chosen = all.find((s) => s.type === "transport" && s.selectedCandidatePairId)?.selectedCandidatePairId;
  const pairs = all.filter((s) => s.type === "candidate-pair");
  return pairs.find((s) => s.id === chosen) ?? pairs.filter((s) => s.nominated).at(-1) ?? null;
}

export class LinkMeter {
  private before = new Map<string, Stat>();
  private at: number | null = null;

  read(state: RTCPeerConnectionState, stats: Iterable<Stat>, naming: Naming, now: number): LinkNumbers {
    const all = new Map<string, Stat>();
    for (const s of stats) all.set(s.id, s);
    const secs = this.at === null ? null : (now - this.at) / 1000;
    /** Quanto um contador andou. Na primeira medida ainda não dá pra saber. */
    const grew = (s: Stat, key: string): number | null => {
      const [is, was] = [num(s[key]), num(this.before.get(s.id)?.[key])];
      return is === null || was === null ? null : Math.max(0, is - was);
    };
    const kbps = (s: Stat, key: string): number | null => {
      const bytes = grew(s, key);
      return bytes === null || !secs ? null : round((bytes * 8) / 1000 / secs);
    };
    const size = (s: Stat) => (num(s.frameWidth) && num(s.frameHeight) ? `${s.frameWidth}x${s.frameHeight}` : null);

    const out: LinkNumbers = {
      state,
      path: null,
      rttMs: null,
      lossPct: null,
      jitterMs: null,
      voiceDb: naming.level("audio"),
      screenDb: naming.level("screen"),
      upKbps: null,
      downKbps: null,
      in: [],
      out: [],
    };
    const pair = activePair(all.values());
    for (const s of all.values()) {
      if (s === pair) {
        const rtt = num(s.currentRoundTripTime);
        if (rtt !== null) out.rttMs = round(rtt * 1000);
        out.path = text(all.get(String(s.localCandidateId))?.candidateType) ?? out.path;
        out.upKbps = kbps(s, "bytesSent") ?? out.upKbps;
        out.downKbps = kbps(s, "bytesReceived") ?? out.downKbps;
      } else if (s.type === "inbound-rtp" && s.kind === "audio") {
        if (naming.incoming(String(s.trackIdentifier)) !== "audio") continue;
        const [got, lost] = [grew(s, "packetsReceived"), grew(s, "packetsLost")];
        if (got !== null && lost !== null && got + lost > 0) out.lossPct = round((lost / (got + lost)) * 100, 1);
        const jitter = num(s.jitter);
        if (jitter !== null) out.jitterMs = round(jitter * 1000);
      } else if (s.type === "inbound-rtp" && s.kind === "video") {
        const what = naming.incoming(String(s.trackIdentifier));
        // Câmera desligada deixa a linha combinada, parada.
        if (!what || !grew(s, "bytesReceived")) continue;
        out.in.push({
          what,
          kbps: kbps(s, "bytesReceived"),
          fps: num(s.framesPerSecond),
          size: size(s),
          freezes: grew(s, "freezeCount") ?? 0,
          frozenSecs: round(grew(s, "totalFreezesDuration") ?? 0, 1),
          dropped: grew(s, "framesDropped") ?? 0,
        });
      } else if (s.type === "outbound-rtp" && s.kind === "video") {
        const what = naming.outgoing(String(s.mid));
        if (!what || !grew(s, "bytesSent")) continue;
        out.out.push({
          what,
          kbps: kbps(s, "bytesSent"),
          fps: num(s.framesPerSecond),
          size: size(s),
          limitedBy: text(s.qualityLimitationReason),
          encoder: text(s.encoderImplementation),
        });
      }
    }
    this.before = all;
    this.at = now;
    return out;
  }
}
