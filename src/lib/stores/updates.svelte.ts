/**
 * Atualização automática: confere ao abrir o app e a cada 6 horas, baixa
 * em segundo plano e avisa quando dá pra reiniciar. Em Ajustes dá pra
 * procurar na hora, com o resultado na tela.
 */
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
    if (this.update) {
      if (manual) this.result = this.ready ? "pronta" : "baixando";
      return;
    }
    if (manual) this.result = "procurando";
    try {
      const update = await updater.check();
      if (!update) {
        if (manual) this.result = "atualizado";
        return;
      }
      this.update = update;
      this.version = update.version;
      if (manual) this.result = "baixando";
      await updater.download(update, (p) => (this.progress = p));
      this.ready = true;
      if (manual) this.result = "pronta";
    } catch (e) {
      // Sem versão publicada ainda, sem internet ou rodando em modo de
      // desenvolvimento: sozinho, não é motivo pra incomodar ninguém.
      console.info("[update]", e);
      this.update = null;
      this.version = null;
      if (manual) this.result = "falhou";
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
