/** O que o botão do microfone mostra, na barra lateral e no pé da chamada. */
import { call } from "./stores/call.svelte";

export type MicButton = {
  /** Aparece desligado. */
  off: boolean;
  label: string;
  /** Pra linha embaixo do seu nome. */
  status: string | null;
};

export function micButton(): MicButton {
  if (call.micOpening) {
    return { off: true, label: "Abrindo o microfone…", status: "Abrindo o microfone…" };
  }
  if (call.micMissing) {
    return { off: true, label: "Sem microfone: tentar abrir de novo", status: "Sem microfone, só ouvindo" };
  }
  return call.muted
    ? { off: true, label: "Ligar microfone", status: "Microfone desligado" }
    : { off: false, label: "Desligar microfone", status: null };
}
