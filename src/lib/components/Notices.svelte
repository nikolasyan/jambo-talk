<script lang="ts">
  /**
   * Aviso de problema de conexão: diz o motivo e o que fazer. Mostra um por
   * vez, o que mais explica o resto (sem internet, todo o resto falha junto).
   * Fechado, só volta se o problema sumir e aparecer de novo.
   */
  import { alerts } from "../alerts.svelte";
  import { commands } from "../api";
  import { netNotice, type Notice } from "../netText";
  import { group } from "../stores/group.svelte";
  import { ui } from "../stores/ui.svelte";
  import Icon from "./Icon.svelte";

  type ActionId = Notice["actions"][number];

  const ACTIONS: Record<ActionId, { label: string; run: () => unknown }> = {
    clock: { label: "Abrir Data e hora", run: () => commands.windowsSettingsOpen("relogio") },
    retry: { label: "Tentar de novo", run: () => group.recheck() },
    details: { label: "Ver detalhes", run: () => ui.showDiagnostics() },
  };

  const active = $derived(netNotice(group));

  let dismissed = $state<string | null>(null);
  $effect(() => {
    if (active?.id !== dismissed) dismissed = null;
  });

  async function run(id: ActionId) {
    try {
      await ACTIONS[id].run();
    } catch (e) {
      console.warn("[aviso]", id, e);
      alerts.show(id === "clock" ? "windows_settings" : "net_test");
    }
  }
</script>

{#if active && active.id !== dismissed}
  <div class="notice" class:calm={active.calm} role="alert">
    <span class="icon"><Icon name="alert" size={20} /></span>
    <div class="body">
      <strong>{active.title}</strong>
      <p>{active.text}</p>
      <div class="actions">
        {#each active.actions as id, i (id)}
          <button class:main={i === 0} onclick={() => run(id)}>{ACTIONS[id].label}</button>
        {/each}
      </div>
    </div>
    <button class="close" aria-label="Fechar aviso" onclick={() => (dismissed = active.id)}>
      <Icon name="x" size={18} />
    </button>
  </div>
{/if}

<style>
  .notice {
    position: fixed;
    top: 76px;
    left: 50%;
    z-index: 15;
    transform: translateX(-50%);
    display: flex;
    align-items: flex-start;
    gap: 12px;
    width: min(460px, calc(100vw - 32px));
    padding: 14px;
    border: 1px solid #7a2338;
    border-radius: 12px;
    background: #2a0f17;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.5);
  }
  .notice.calm {
    border-color: var(--line);
    background: var(--side);
  }
  .icon {
    display: flex;
    color: var(--pink);
  }
  .calm .icon {
    color: var(--amber);
  }
  .body {
    flex: 1;
    min-width: 0;
  }
  strong {
    display: block;
    font-size: 14px;
  }
  p {
    margin: 4px 0 0;
    color: var(--muted);
    font-size: 13px;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 12px;
  }
  .actions button {
    height: 32px;
    padding: 0 14px;
    border: 1px solid var(--line);
    border-radius: 99px;
    background: transparent;
    font-size: 13px;
    font-weight: 700;
  }
  .actions .main {
    border-color: var(--jambo);
    background: var(--jambo);
    color: #fff;
  }
  .close {
    display: flex;
    padding: 4px;
    border: 0;
    border-radius: 8px;
    background: transparent;
    color: var(--muted);
  }
</style>
