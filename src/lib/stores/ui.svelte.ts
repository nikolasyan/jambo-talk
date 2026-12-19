/** Qual tela está aberta, o modo expandido e a coluna de membros. */

const MEMBERS_KEY = "jambo.membros";

export type View = "canais" | "diagnostico" | "inicio";

class UiStore {
  view = $state<View>("canais");
  /** Esconde as colunas pra ver vídeo e tela maiores. */
  expanded = $state(false);
  /** Quem está em destaque no modo expandido: `id:cam` ou `id:screen`. */
  focus = $state<string | null>(null);
  /** Coluna da direita (online e offline) aberta. Fica salvo no PC. */
  membersOpen = $state(localStorage.getItem(MEMBERS_KEY) !== "fechada");

  toggleMembers(): void {
    this.membersOpen = !this.membersOpen;
    localStorage.setItem(MEMBERS_KEY, this.membersOpen ? "aberta" : "fechada");
  }

  showDiagnostics(): void {
    this.view = "diagnostico";
  }

  /** Volta pra tela de nome, foto e código do grupo. */
  showStart(): void {
    this.view = "inicio";
  }

  showChannels(): void {
    this.view = "canais";
  }

  expand(focus: string | null = null): void {
    this.focus = focus;
    this.expanded = true;
  }

  collapse(): void {
    this.expanded = false;
    this.focus = null;
  }
}

export const ui = new UiStore();
