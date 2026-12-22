/**
 * Os avisos de erro que estão na tela (`components/Alerts.svelte`). Qualquer parte do app
 * pode chamar: não depende de store nenhum.
 */
import { PROBLEMS, type ProblemId } from "./problems";

/** Quanto um problema que se repete fica quieto depois de fechado. */
const QUIET_MS = 10 * 60_000;

class Alerts {
  /** Do mais novo pro mais velho, sem repetir. */
  list = $state.raw<ProblemId[]>([]);
  private closed = new Map<ProblemId, number>();

  /** Avisa. Não muda nada se o mesmo aviso já está na tela. */
  show(id: ProblemId): void {
    if (this.list.includes(id)) return;
    const at = this.closed.get(id);
    if (PROBLEMS[id].repeats && at !== undefined && performance.now() - at < QUIET_MS) return;
    this.list = [id, ...this.list];
  }

  /** A pessoa fechou o aviso. */
  close(id: ProblemId): void {
    this.closed.set(id, performance.now());
    this.solved(id);
  }

  /** O problema acabou: tira o aviso, e ele pode voltar na hora se falhar outra vez. */
  solved(id: ProblemId): void {
    if (this.list.includes(id)) this.list = this.list.filter((other) => other !== id);
  }
}

export const alerts = new Alerts();
