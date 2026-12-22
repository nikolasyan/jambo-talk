/**
 * Atualização automática: confere ao abrir o app e a cada 6 horas, baixa
 * em segundo plano e avisa quando dá pra reiniciar. Em Ajustes dá pra
 * procurar na hora, com o resultado na tela.
 */
import { alerts } from "../alerts.svelte";
import { updater, type Update } from "../api";

const EVERY_MS = 6 * 60 * 60 * 1000;

/** O que aconteceu na última procura feita pelo botão. */
export type CheckResult = "procurando" | "atualizado" | "baixando" | "pronta" | "falhou" | null;

class UpdatesStore {
  /** Versão nova encontrada, ou `null`. */
  version = $state<string | null>(null);
  /** Progresso do download, de 0 a 1. */
  progress = $state(0);
  ready = $state(false);
  installing = $state(false);
  error = $state<string | null>(null);
  /** Versão instalada agora. */
  current = $state<string | null>(null);
  /** Resultado da procura pelo botão de Ajustes. */
  result = $state<CheckResult>(null);

  private update: Update | null = null;
  private started = false;
  /** A procura correndo agora: o botão no meio dela espera a mesma. */
  private searching: Promise<void> | null = null;
  /** Alguém clicou no botão e espera a resposta. */
  private asked = false;

  start(): void {
    if (this.started) return;
    this.started = true;
    updater
      .currentVersion()
      .then((v) => (this.current = v))
      .catch(() => {});
    void this.checkNow();
    window.setInterval(() => void this.checkNow(), EVERY_MS);
  }

  /**
   * Procura versão nova. Sozinho (`manual` falso) não incomoda ninguém se
   * falhar; pelo botão, o resultado aparece em `result`.
   */
  async checkNow(manual = false): Promise<void> {
    if (manual) {
      this.asked = true;
      this.result = this.ready ? "pronta" : this.update ? "baixando" : "procurando";
    }
    if (this.ready) return;
    this.searching ??= this.search().finally(() => {
      this.searching = null;
      this.asked = false;
    });
    await this.searching;
  }

  private async search(): Promise<void> {
    try {
      const update = await updater.check();
      if (!update) {
        this.answer("atualizado");
        return;
      }
      this.update = update;
      this.version = update.version;
      this.answer("baixando");
      await updater.download(update, (p) => (this.progress = p));
      this.ready = true;
      alerts.solved("update");
      this.answer("pronta");
    } catch (e) {
      // Procurar sozinho e falhar não incomoda ninguém: sem internet, já há outro aviso.
      // Achar uma versão nova e não conseguir baixar, sim.
      console.info("[update]", e);
      if (this.update) alerts.show("update");
      this.update = null;
      this.version = null;
      this.answer("falhou");
    }
  }

  /** O resultado só aparece pra quem clicou no botão. */
  private answer(result: CheckResult): void {
    if (this.asked) this.result = result;
  }

  async installNow(): Promise<void> {
    if (!this.update || !this.ready) return;
    this.installing = true;
    try {
      await updater.installAndRestart(this.update);
    } catch (e) {
      this.installing = false;
      this.error = `Não consegui instalar (${e}). Feche o app pelo ícone perto do relógio, abra e tente de novo.`;
    }
  }
}

export const updates = new UpdatesStore();
