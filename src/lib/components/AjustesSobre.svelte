<script lang="ts">
  /** Aba Sobre dos Ajustes: versão, atualização, diagnóstico e logs. */
  import { commands } from "../api";
  import { exportDiagnostics } from "../diagnostics";
  import { ui } from "../stores/ui.svelte";
  import { updates } from "../stores/updates.svelte";
  import Icon from "./Icon.svelte";

  let { onclose }: { onclose: () => void } = $props();

  let exporting = $state(false);
  let exported = $state<{ file?: string; error?: string }>({});

  async function exportFile() {
    exporting = true;
    exported = {};
    try {
      exported = { file: await exportDiagnostics() };
    } catch (e) {
      console.warn("[diagnóstico] exportar", e);
      exported = { error: String(e) };
    } finally {
      exporting = false;
    }
  }
</script>

<div class="box">
  <strong>Versão {updates.current ?? "…"}</strong>
  <span class="help" role="status">
    {#if updates.ready}
      A versão {updates.version} já foi baixada.
    {:else if updates.result === "procurando"}
      Procurando…
    {:else if updates.version}
      Baixando a versão {updates.version}… {Math.round(updates.progress * 100)}%
    {:else if updates.result === "atualizado"}
      Você já está na versão mais nova.
    {:else if updates.result === "falhou"}
      Não consegui conferir agora. Confira a internet e tente de novo.
    {:else}
      O app procura sozinho ao abrir e a cada 6 horas.
    {/if}
  </span>
  {#if updates.ready}
    <button class="ghost" onclick={() => updates.installNow()} disabled={updates.installing}>
      {updates.installing ? "Instalando…" : "Reiniciar agora"}
    </button>
  {:else}
    <button
      class="ghost"
      onclick={() => updates.checkNow(true)}
      disabled={updates.result === "procurando" || !!updates.version}
    >
      <Icon name="refresh" size={18} />
      Procurar atualizações
    </button>
  {/if}
</div>
<div class="actions">
  <button
    class="ghost"
    onclick={() => {
      ui.showDiagnostics();
      onclose();
    }}
  >
    <Icon name="refresh" size={18} />
    Testar conexão
  </button>
  <button class="ghost" onclick={() => commands.logsOpen().catch((e) => console.warn(e))}>
    <Icon name="download" size={18} />
    Abrir pasta dos logs
  </button>
</div>
<div class="box">
  <strong>Algo deu errado?</strong>
  <span class="help">
    Exporte o diagnóstico e mande o arquivo pra quem cuida do app. Vão os logs e os números das chamadas dos últimos
    7 dias, a versão do Windows, seus ajustes e o nome dos seus aparelhos. Não vão áudio, vídeo, IPs nem o código do grupo.
  </span>
  <button class="ghost" onclick={exportFile} disabled={exporting}>
    <Icon name="download" size={18} />
    {exporting ? "Juntando…" : "Exportar diagnóstico"}
  </button>
  {#if exported.file}
    <span class="help" role="status">Pronto: {exported.file}, na pasta Downloads.</span>
  {:else if exported.error}
    <span class="error" role="alert">{exported.error}</span>
  {/if}
</div>
