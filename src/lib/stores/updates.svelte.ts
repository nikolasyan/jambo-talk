/**
 * Atualização automática: confere ao abrir o app e a cada 6 horas, baixa
 * em segundo plano e avisa quando dá pra reiniciar.
 */
import { updater, type Update } from "../api";

const EVERY_MS = 6 * 60 * 60 * 1000;

class UpdatesStore {
  /** Versão nova encontrada, ou `null`. */
  version = $state<string | null>(null);
  /** Progresso do download, de 0 a 1. */
  progress = $state(0);
  ready = $state(false);
  installing = $state(false);
  error = $state<string | null>(null);

  private update: Update | null = null;
  private started = false;

  start(): void {
    if (this.started) return;
    this.started = true;
    void this.checkNow();
    window.setInterval(() => void this.checkNow(), EVERY_MS);
  }

  async checkNow(): Promise<void> {
    if (this.update) return;
    try {
      const update = await updater.check();
      if (!update) return;
      this.update = update;
      this.version = update.version;
      await updater.download(update, (p) => (this.progress = p));
      this.ready = true;
    } catch (e) {
      // Sem versão publicada ainda, sem internet ou rodando em modo de
      // desenvolvimento: não é motivo pra incomodar ninguém.
      console.info("[update]", e);
      this.update = null;
      this.version = null;
    }
  }

  async installNow(): Promise<void> {
    if (!this.update || !this.ready) return;
    this.installing = true;
    try {
      await updater.installAndRestart(this.update);
    } catch (e) {
      this.installing = false;
      this.error = `Não consegui instalar: ${e}`;
    }
  }
}

export const updates = new UpdatesStore();
