<script lang="ts">
  /**
   * Aviso de problema de conexão: diz o motivo e o que fazer. Mostra um por
   * vez, o que mais explica o resto (sem internet, todo o resto falha junto).
   * Fechado, só volta se o problema sumir e aparecer de novo.
   */
  import { commands } from "../api";
  import { clockOffsetText, CLOCK_FIX } from "../netText";
  import { group } from "../stores/group.svelte";
  import { ui } from "../stores/ui.svelte";
  import Icon from "./Icon.svelte";

  type Action = { label: string; run: () => unknown };
  type Notice = { id: string; title: string; text: string; actions: Action[]; calm?: boolean };

  const retry: Action = { label: "Tentar de novo", run: () => group.recheck() };
  const details: Action = { label: "Ver detalhes", run: () => ui.showDiagnostics() };

  const active = $derived.by((): Notice | null => {
    const r = group.report;
    if (!r) return null;
    const alone = r.neighbors === 0;

    if (!group.internet && alone) {
      return {
        id: "internet",
        title: "Este PC está sem internet",
        text: "Confira o Wi-Fi ou o cabo. Quando a internet voltar, o app reconecta sozinho.",
        actions: [retry],
      };
    }
    if (r.clock === "failed") {
      return {
        id: "relogio",
        title: `O relógio deste PC está ${clockOffsetText(r.clockOffsetSecs ?? 0)}`,
        text: `Com a hora errada, o app não consegue achar a galera. ${CLOCK_FIX}`,
        actions: [
          { label: "Abrir Data e hora", run: () => commands.windowsSettingsOpen("relogio") },
          retry,
        ],
      };
    }
    if (alone && r.relay === "failed" && r.dht === "failed") {
      return {
        id: "bloqueio",
        title: "Nada de fora respondeu",
        text: "Pode ser a internet, um antivírus ou um firewall bloqueando o Jambo Talk.",
        actions: [retry, details],
      };
    }
    if (group.net === "offline") {
      return {
        id: "caiu",
        title: "A conexão com o grupo caiu",
        text: r.retryInSecs ? `Tentando de novo em ${r.retryInSecs}s.` : "Tentando de novo…",
        actions: [retry, details],
      };
    }
    if (alone && r.dht === "failed") {
      return {
        id: "dht",
        title: "Esta rede está barrando a busca do grupo",
        text: "Libere o Jambo Talk no Firewall do Windows, em redes privadas e públicas. Se continuar, tente outra rede.",
        actions: [retry, details],
      };
    }
    if (group.searchingLong) {
      return {
        id: "ninguem",
        title: "Ainda não achei ninguém",
        text: "Pode ser que ninguém esteja com o app aberto. Se tem gente online, confira se o código do grupo é igual ao deles.",
        actions: [retry, details],
        calm: true,
      };
    }
    return null;
  });

  let dismissed = $state<string | null>(null);
  $effect(() => {
    if (active?.id !== dismissed) dismissed = null;
  });

  async function run(action: Action) {
    try {
      await action.run();
    } catch (e) {
      console.warn("[aviso]", action.label, e);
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
        {#each active.actions as action, i (action.label)}
          <button class:main={i === 0} onclick={() => run(action)}>{action.label}</button>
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
