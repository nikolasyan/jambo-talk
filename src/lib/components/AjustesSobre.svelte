<script lang="ts">
  /** Aba Sobre dos Ajustes: versão, atualização, diagnóstico e logs. */
  import { commands } from "../api";
  import { ui } from "../stores/ui.svelte";
  import { updates } from "../stores/updates.svelte";
  import Icon from "./Icon.svelte";

  let { onclose }: { onclose: () => void } = $props();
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
