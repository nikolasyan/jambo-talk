<script lang="ts">
  /**
   * Tela principal: canais à esquerda, o canal no centro, membros à direita.
   * No modo expandido as duas colunas somem.
   */
  import CallView from "../lib/components/CallView.svelte";
  import ChannelPreview from "../lib/components/ChannelPreview.svelte";
  import Icon from "../lib/components/Icon.svelte";
  import MemberList from "../lib/components/MemberList.svelte";
  import Sidebar from "../lib/components/Sidebar.svelte";
  import { people } from "../lib/names";
  import { call } from "../lib/stores/call.svelte";
  import { group } from "../lib/stores/group.svelte";
  import { ui } from "../lib/stores/ui.svelte";

  let picked = $state<string | null>(null);
  // Se o canal escolhido for apagado, volta pro primeiro.
  const selected = $derived(
    (group.hasChannel(picked) ? picked : null) ?? call.channel ?? group.channels[0]?.id ?? "geral",
  );
  const count = $derived(group.inChannel(selected).length);
  const expanded = $derived(ui.expanded && call.channel === selected);
</script>

<div class="layout">
  {#if !expanded}<Sidebar {selected} onselect={(c) => (picked = c)} />{/if}

  <main>
    {#if !expanded}
      <header>
        <Icon name="volume" />
        <h2>{group.channelName(selected)}</h2>
        <span class="count">{count ? `${people(count)} no canal` : "Canal vazio"}</span>
      </header>
    {/if}
    {#if group.net === "offline" && !expanded}
      <button class="offline" onclick={() => group.recheck()}>
        <Icon name="alert" size={18} />
        <span>
          Sem conexão com o grupo.
          {group.report?.retryInSecs
            ? `Tentando de novo em ${group.report.retryInSecs}s.`
            : "Tentando de novo…"}
        </span>
        <strong>Tentar agora</strong>
      </button>
    {/if}
    {#if call.channel === selected}
      <CallView channel={selected} />
    {:else}
      <ChannelPreview channel={selected} />
    {/if}
  </main>

  {#if !expanded}<MemberList />{/if}
</div>

<style>
  .layout {
    flex: 1;
    min-height: 0;
    display: flex;
  }
  main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg);
  }
  header {
    position: relative;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 64px;
    padding: 0 24px;
    border-bottom: 1px solid var(--line-soft);
    color: var(--muted);
  }
  h2 {
    margin: 0;
    color: var(--ink);
    font: 700 18px/1 var(--font-title);
    letter-spacing: -0.02em;
  }
  .count {
    margin-left: auto;
    font-size: 13px;
  }
  .offline {
    position: relative;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 12px 24px 0;
    padding: 10px 14px;
    border: 1px solid #5c1a2b;
    border-radius: 10px;
    background: #2a0f17;
    color: var(--pink-soft);
    text-align: left;
  }
  .offline span {
    flex: 1;
  }
  .offline strong {
    color: var(--ink);
  }
</style>
