/** Qual tela está aberta, o modo expandido, a coluna de membros e a faixa de quadros. */

const MEMBERS_KEY = "jambo.membros";
const STRIP_KEY = "jambo.faixa";
const SHARING_KEY = "jambo.soQuemCompartilha";

export type View = "canais" | "diagnostico" | "inicio";

class UiStore {
  view = $state<View>("canais");
  /** Esconde as colunas pra ver vídeo e tela maiores. */
  expanded = $state(false);
  /** Quem está em destaque no modo expandido: `id:cam` ou `id:screen`. */
  focus = $state<string | null>(null);
  /** No modo expandido, todas as telas do mesmo tamanho em vez de uma em destaque. */
  divided = $state(false);
  /** Esconde o quadro de quem está sem câmera e sem tela. Fica salvo no PC. */
  onlySharing = $state(localStorage.getItem(SHARING_KEY) === "sim");
  /** Coluna da direita (online e offline) aberta. Fica salvo no PC. */
  membersOpen = $state(localStorage.getItem(MEMBERS_KEY) !== "fechada");

  /** Faixa de quadros embaixo do que está em destaque. Minimizada, vira só
   * as fotos por cima da tela. Fica salvo no PC. */
  stripOpen = $state(localStorage.getItem(STRIP_KEY) !== "fechada");

  /** Cesta de jambos à mostra. Começa escondida toda vez que o app abre. */
  basketOpen = $state(false);

  /** O jambo do logo mostra e esconde a cesta, que mora na coluna da direita. */
  toggleBasket(): void {
    const showing = this.basketOpen && this.membersOpen;
    this.basketOpen = !showing;
    if (!showing && !this.membersOpen) this.toggleMembers();
  }

  toggleStrip(): void {
    this.stripOpen = !this.stripOpen;
    localStorage.setItem(STRIP_KEY, this.stripOpen ? "aberta" : "fechada");
  }

  toggleOnlySharing(): void {
    this.onlySharing = !this.onlySharing;
    localStorage.setItem(SHARING_KEY, this.onlySharing ? "sim" : "nao");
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
    this.divided = false;
    this.expanded = true;
  }

  /** Abre o modo expandido com todas as telas dividindo o espaço. */
  divide(): void {
    this.focus = null;
    this.divided = true;
    this.expanded = true;
  }

  collapse(): void {
    this.expanded = false;
    this.divided = false;
    this.focus = null;
  }
}

export const ui = new UiStore();
