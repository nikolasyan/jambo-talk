<script lang="ts">
  /** Aba Sobre dos Ajustes: versão, atualização, diagnóstico e logs. */
  import { alerts } from "../alerts.svelte";
  import { commands } from "../api";
  import { ui } from "../stores/ui.svelte";
  import { updates } from "../stores/updates.svelte";
  import ExportButton from "./ExportButton.svelte";
  import Icon from "./Icon.svelte";

  let { onclose }: { onclose: () => void } = $props();

  function openLogs() {
    commands.logsOpen().catch((e) => {
      console.warn("[logs] abrir", e);
      alerts.show("logs_folder");
    });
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
  <button class="ghost" onclick={openLogs}>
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
  <ExportButton />
</div>
