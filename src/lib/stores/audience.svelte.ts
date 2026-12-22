/**
 * Quem está assistindo a tela de quem.
 *
 * Cada PC conta pros outros que telas vê (o `pulse` da malha), e aqui isso vira a
 * lista de espectadores de cada tela e o som de quando alguém começa ou para de ver
 * a sua. Assistir é receber a imagem com o Jambo à vista.
 */
import type { MemberView } from "../api";

/**
 * Janela escondida por mais que isto deixa de contar como "assistindo". Uma olhada
 * em outra janela não faz a pessoa sair e voltar da plateia.
 */
const VIEW_GRACE_MS = 30_000;

/** Junta quem entra ou sai da plateia quase ao mesmo tempo num som só. */
const TOGETHER_MS = 500;

/** Quem já estava no canal quando a transmissão começa chega sem som: seriam vários
 * de uma vez, e ninguém "entrou". */
const QUIET_MS = 3_000;

export type AudienceHooks = {
  /** De quem a tela chega aqui agora, ou `null` fora de uma chamada. */
  receiving: () => string[] | null;
  /** Conta pra todo mundo de quem você vê a tela. */
  tell: (viewing: string[]) => void;
  /** Quem vê a sua tela agora. */
  mine: () => MemberView[];
  /** Essa pessoa ainda está no canal. */
  here: (id: string) => boolean;
  touch: (which: "plateia_entrou" | "plateia_saiu") => void;
};

export class Audience {
  /** De quem cada pessoa está vendo a tela, pelo id de quem assiste. */
  private viewing = $state.raw<Record<string, readonly string[]>>({});
  /** De quem você está vendo a tela. */
  private myViewing = $state.raw<readonly string[]>([]);

  /** O Jambo está à vista, ou esteve há pouco. */
  private looking = true;
  private lookTimer: number | undefined;

  /** Você está compartilhando a tela. */
  private sharing = false;
  /** Quem estava vendo a sua tela no último som. */
  private counted = new Set<string>();
  private countTimer: number | undefined;
  private quietUntil = 0;

  constructor(private readonly hooks: AudienceHooks) {}

  /** Quem do canal está vendo a tela dessa pessoa, com você no meio. */
  of(id: string, inside: MemberView[]): MemberView[] {
    return inside.filter((m) => m.id !== id && (m.isMe ? this.myViewing : this.viewing[m.id])?.includes(id));
  }

  /** Alguém contou que telas está vendo. */
  heard(id: string, viewing: readonly string[]): void {
    this.viewing = { ...this.viewing, [id]: viewing };
    this.count();
  }

  /** A conexão com alguém fechou. */
  forget(id: string): void {
    const { [id]: _, ...rest } = this.viewing;
    this.viewing = rest;
    this.count();
  }

  /** A janela do Jambo apareceu ou sumiu (bandeja, minimizada). */
  setWindowShown(shown: boolean): void {
    window.clearTimeout(this.lookTimer);
    if (shown) {
      this.looking = true;
      this.sync();
      return;
    }
    this.lookTimer = window.setTimeout(() => {
      this.looking = false;
      this.sync();
    }, VIEW_GRACE_MS);
  }

  /** Conta pra todo mundo que telas você está vendo, se mudou. */
  sync(): void {
    const receiving = this.hooks.receiving();
    if (!receiving) return;
    const now = this.looking ? receiving.sort() : [];
    if (now.join() === this.myViewing.join()) return;
    this.myViewing = now;
    this.hooks.tell(now);
  }

  /** Você começou ou parou de compartilhar a tela. */
  share(on: boolean): void {
    this.sharing = on;
    if (on) {
      this.quietUntil = performance.now() + QUIET_MS;
    } else {
      window.clearTimeout(this.countTimer);
      this.counted.clear();
    }
  }

  /** Toca quando alguém começa ou para de ver a sua tela. */
  count(): void {
    if (!this.sharing) return;
    window.clearTimeout(this.countTimer);
    this.countTimer = window.setTimeout(() => {
      const before = this.counted;
      const now = new Set(this.hooks.mine().map((m) => m.id));
      this.counted = now;
      if (performance.now() < this.quietUntil) return;
      // Quem saiu do canal já tocou o aviso de saída.
      const left = [...before].some((id) => !now.has(id) && this.hooks.here(id));
      if ([...now].some((id) => !before.has(id))) this.hooks.touch("plateia_entrou");
      else if (left) this.hooks.touch("plateia_saiu");
    }, TOGETHER_MS);
  }

  /** Saiu do canal. */
  clear(): void {
    this.share(false);
    this.viewing = {};
    this.myViewing = [];
  }
}
