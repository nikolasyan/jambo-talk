/** Qual tela está aberta, o modo expandido, a coluna de membros e a faixa de quadros. */

const MEMBERS_KEY = "jambo.membros";
const STRIP_KEY = "jambo.faixa";

export type View = "canais" | "diagnostico" | "inicio";

class UiStore {
  view = $state<View>("canais");
  /** Esconde as colunas pra ver vídeo e tela maiores. */
  expanded = $state(false);
  /** Quem está em destaque no modo expandido: `id:cam` ou `id:screen`. */
  focus = $state<string | null>(null);
  /** Coluna da direita (online e offline) aberta. Fica salvo no PC. */
  membersOpen = $state(localStorage.getItem(MEMBERS_KEY) !== "fechada");

  /** Faixa de quadros embaixo do que está em destaque. Minimizada, vira só
   * as fotos por cima da tela. Fica salvo no PC. */
  stripOpen = $state(localStorage.getItem(STRIP_KEY) !== "fechada");

  toggleStrip(): void {
    this.stripOpen = !this.stripOpen;
    localStorage.setItem(STRIP_KEY, this.stripOpen ? "aberta" : "fechada");
  }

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
