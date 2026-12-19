/**
 * Como está a sua conexão com uma pessoa da chamada, em palavras: o que o
 * WebRTC mediu vira "boa", "ruim", "conectando", com o motivo provável.
 */

/** O que a malha mediu de uma conexão. */
export type LinkSample = {
  state: RTCPeerConnectionState;
  /** O outro lado já respondeu alguma vez nesta tentativa. */
  answered: boolean;
  /** Vezes que o vigia já tentou de novo. */
  attempts: number;
  /** Há quantos segundos está conectada ou tentando. */
  secs: number;
  /** Ida e volta, em ms. */
  rttMs: number | null;
  /** Parte do som que se perdeu desde a última medida, de 0 a 1. */
  loss: number | null;
  /** Segundos sem chegar nada de som. */
  silentSecs: number;
};

export type LinkTone = "good" | "warn" | "bad";

export type LinkStatus = {
  tone: LinkTone;
  title: string;
  detail: string;
  /** Vale oferecer "Tentar de novo". */
  canRetry: boolean;
};

/** Sem som por mais que isso, algo está errado: até mudo manda silêncio. */
const SILENT_SECS = 8;

export function duration(secs: number): string {
  if (secs < 60) return `${Math.max(1, Math.round(secs))} s`;
  const min = Math.floor(secs / 60);
  return min < 60 ? `${min} min` : `${Math.floor(min / 60)} h ${min % 60} min`;
}

export function describeLink(s: LinkSample): LinkStatus {
  if (s.state !== "connected") {
    const tries = s.attempts ? ` · tentativa ${s.attempts + 1}` : "";
    const title = `Conectando há ${duration(s.secs)}${tries}`;
    if (!s.attempts && s.state !== "failed") {
      return { tone: "warn", title, detail: "Costuma levar poucos segundos.", canRetry: false };
    }
    return {
      tone: "bad",
      title,
      detail: s.answered
        ? "O app dessa pessoa responde, mas as duas redes não conseguem se ligar direto. É comum em 4G, Wi-Fi de empresa, VPN ou firewall."
        : "O app dessa pessoa ainda não respondeu. Ela pode estar com a internet instável ou com uma versão antiga do Jambo.",
      canRetry: true,
    };
  }

  const numbers = [
    s.rttMs === null ? null : `atraso de ${Math.round(s.rttMs)} ms`,
    s.loss === null ? null : `${Math.round(s.loss * 100)}% do som perdido`,
    `há ${duration(s.secs)}`,
  ].filter(Boolean);
  const detail = numbers.join(" · ");

  if (s.silentSecs >= SILENT_SECS) {
    return {
      tone: "bad",
      title: "Conectado, mas o som não está chegando",
      detail: `Sem receber nada há ${duration(s.silentSecs)}.`,
      canRetry: true,
    };
  }
  const rtt = s.rttMs ?? 0;
  const loss = s.loss ?? 0;
  if (loss >= 0.1 || rtt >= 400) {
    const why = loss >= 0.1 ? "a voz pode picotar" : "a conversa pode atrasar";
    return { tone: "bad", title: `Conexão ruim: ${why}`, detail, canRetry: true };
  }
  if (loss >= 0.03 || rtt >= 200) {
    return { tone: "warn", title: "Conexão razoável", detail, canRetry: false };
  }
  return { tone: "good", title: "Conexão boa", detail, canRetry: false };
}
