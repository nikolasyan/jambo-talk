/** Qual menu de volume está aberto (um por vez): da voz ou do som da tela. */

export type VolumeKind = "voz" | "tela";

class VolumeMenuStore {
  open = $state<{ id: string; name: string; kind: VolumeKind; x: number; y: number } | null>(null);

  /** Abre no lugar do clique com o botão direito. Você mesmo não tem menu. */
  show(event: MouseEvent, id: string, name: string, isMe: boolean, kind: VolumeKind = "voz"): void {
    event.preventDefault();
    if (isMe) return;
    this.open = { id, name, kind, x: event.clientX, y: event.clientY };
  }

  close(): void {
    this.open = null;
  }
}

export const volumeMenu = new VolumeMenuStore();
