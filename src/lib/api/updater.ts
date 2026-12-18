/**
 * Atualização automática, pelos plugins do Tauri.
 *
 * O app confere os Releases do GitHub (endereço em `tauri.conf.json`), baixa
 * a versão nova e confere a assinatura antes de instalar.
 */
import { getVersion } from "@tauri-apps/api/app";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";

export type { Update };

export const updater = {
  /** Versão do app instalado, como "0.1.0". */
  currentVersion: () => getVersion(),

  /** Procura versão nova. `null` se já está na última. */
  check: () => check(),

  /** Baixa a versão nova, avisando o progresso de 0 a 1. */
  download: async (update: Update, onProgress: (fraction: number) => void): Promise<void> => {
    let total = 0;
    let received = 0;
    await update.download((event) => {
      if (event.event === "Started") total = event.data.contentLength ?? 0;
      if (event.event === "Progress") {
        received += event.data.chunkLength;
        if (total) onProgress(Math.min(1, received / total));
      }
      if (event.event === "Finished") onProgress(1);
    });
  },

  /** Instala o que foi baixado e abre o app de novo. */
  installAndRestart: async (update: Update): Promise<void> => {
    await update.install();
    await relaunch();
  },
};
