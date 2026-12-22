/**
 * Registro de desempenho da chamada: a cada 10 s, uma linha com os números de
 * cada conexão. O Rust acrescenta a CPU e a memória e grava num arquivo deste PC
 * (ADR 0014). Só números: nada de áudio, vídeo, nomes ou IPs. Cada pessoa aparece
 * pelo fim do id, como no log.
 */
import { commands } from "./api";
import type { LinkNumbers } from "./rtc/metrics";

export const LOG_EVERY_MS = 10_000;

export type CallState = {
  mic: boolean;
  cam: boolean;
  screen: boolean;
  /** Modo de voz: aberto ou apertar. */
  voice: string;
};

/** Começa a registrar. Devolve a função que para. */
export function logCall(state: () => CallState, numbers: () => Promise<Record<string, LinkNumbers>>): () => void {
  let stopped = false;
  /** Uma medida por vez, mesmo com o PC engasgado. */
  let busy = false;
  let warned = false;

  const write = async (what: "entrou" | "medida" | "saiu") => {
    if (busy) return;
    busy = true;
    try {
      const people = Object.entries(what === "saiu" ? {} : await numbers()).map(([id, n]) => ({ id: id.slice(-4), ...n }));
      if (stopped && what !== "saiu") return;
      await commands.metricsWrite({ em: new Date().toISOString(), o: what, eu: state(), pessoas: people });
    } catch (e) {
      // Uma vez só: sem isso, um disco cheio encheria o log também.
      if (!warned) console.warn("[registro] desempenho", e);
      warned = true;
    } finally {
      busy = false;
    }
  };

  void write("entrou");
  const timer = window.setInterval(() => void write("medida"), LOG_EVERY_MS);
  return () => {
    if (stopped) return;
    stopped = true;
    window.clearInterval(timer);
    busy = false;
    void write("saiu");
  };
}
