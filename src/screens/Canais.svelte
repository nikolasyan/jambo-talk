<script lang="ts">
  /** Tela principal: canais à esquerda, o canal no centro, membros à direita. */
  import CallView from "../lib/components/CallView.svelte";
  import ChannelPreview from "../lib/components/ChannelPreview.svelte";
  import Icon from "../lib/components/Icon.svelte";
  import MemberList from "../lib/components/MemberList.svelte";
  import Sidebar from "../lib/components/Sidebar.svelte";
  import { people } from "../lib/names";
  import { call } from "../lib/stores/call.svelte";
  import { group } from "../lib/stores/group.svelte";

  let picked = $state<string | null>(null);
  const selected = $derived(picked ?? call.channel ?? group.channels[0] ?? "Geral");
  const count = $derived(group.inChannel(selected).length);
</script>

<div class="layout">
  <Sidebar {selected} onselect={(c) => (picked = c)} />

  <main>
    <header>
      <Icon name="volume" />
      <h2>{selected}</h2>
      <span class="count">{count ? `${people(count)} no canal` : "Canal vazio"}</span>
    </header>
    {#if call.channel === selected}
      <CallView channel={selected} />
    {:else}
      <ChannelPreview channel={selected} />
    {/if}
  </main>

  <MemberList />
</div>

<style>
  .layout {
    height: 100%;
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
</style>
