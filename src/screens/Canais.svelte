<script lang="ts">
  /**
   * Tela principal: canais à esquerda, o canal no centro, membros à direita.
   * No modo expandido as duas colunas somem.
   */
  import CallView from "../lib/components/CallView.svelte";
  import ChannelPreview from "../lib/components/ChannelPreview.svelte";
  import Conexoes from "../lib/components/Conexoes.svelte";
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
  /** Cor do botão de conexões: verde com todos, amarelo conectando, rosa insistindo. */
  const links = $derived.by(() => {
    const others = group.inChannel(selected).filter((m) => !m.isMe);
    if (others.some((m) => call.peerAttempts[m.id])) return "bad";
    return others.every((m) => call.peerState[m.id] === "connected") ? "good" : "warn";
  });
  let showLinks = $state(false);
  const expanded = $derived(ui.expanded && call.channel === selected);
</script>

<div class="layout">
  {#if !expanded}<Sidebar {selected} onselect={(c) => (picked = c)} />{/if}

  <main>
    {#if !expanded}
      <header>
        <Icon name="volume" />
        <h2>{group.channelName(selected)}</h2>
        {#if call.channel === selected && count > 1}
          <button class={`links ${links}`} title="Ver a sua conexão com cada pessoa" onclick={() => (showLinks = true)}>
            <Icon name="signal" size={16} />
            Conexões
          </button>
        {/if}
        <span class="count">{count ? `${people(count)} no canal` : "Canal vazio"}</span>
      </header>
    {/if}
    {#if call.channel === selected}
      <CallView channel={selected} />
    {:else}
      <ChannelPreview channel={selected} />
    {/if}
  </main>

  {#if !expanded}<MemberList />{/if}
</div>

{#if showLinks}<Conexoes onclose={() => (showLinks = false)} />{/if}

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
  .links {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 32px;
    margin-left: auto;
    padding: 0 14px;
    border: 1px solid var(--line);
    border-radius: 99px;
    background: transparent;
    color: var(--ink-soft);
    font-size: 13px;
    font-weight: 700;
  }
  .links.good :global(svg) {
    color: var(--leaf);
  }
  .links.warn :global(svg) {
    color: var(--amber);
  }
  .links.bad :global(svg) {
    color: var(--pink);
  }
  .links + .count {
    margin-left: 0;
  }
  .count {
    margin-left: auto;
    font-size: 13px;
  }
</style>
