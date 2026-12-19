<script lang="ts">
  /**
   * A sua conexão com cada pessoa do canal: uma linha por amigo, com o estado,
   * o atraso, a perda e o motivo provável quando não conecta. Só mostra as suas
   * conexões, não as que os outros têm entre si.
   */
  import { onMount } from "svelte";

  import { describeLink, type LinkSample } from "../rtc/linkStatus";
  import { call } from "../stores/call.svelte";
  import { group } from "../stores/group.svelte";
  import Avatar from "./Avatar.svelte";
  import Icon from "./Icon.svelte";

  let { onclose }: { onclose: () => void } = $props();

  const REFRESH_MS = 2000;

  let samples = $state.raw<Record<string, LinkSample>>({});
  /** Em quem acabou de clicar "Tentar de novo". */
  let retried = $state<string | null>(null);

  const people = $derived(
    call.channel ? group.inChannel(call.channel).filter((m) => !m.isMe) : [],
  );

  async function refresh() {
    samples = await call.measureLinks();
  }

  function retry(id: string) {
    retried = id;
    call.retryLink(id);
    window.setTimeout(() => {
      if (retried === id) retried = null;
      void refresh();
    }, 3000);
  }

  onMount(() => {
    void refresh();
    const timer = window.setInterval(() => void refresh(), REFRESH_MS);
    return () => window.clearInterval(timer);
  });
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />

<div class="backdrop" role="presentation" onclick={(e) => e.target === e.currentTarget && onclose()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-label="Suas conexões" tabindex="-1">
    <header>
      <div>
        <h2>Suas conexões</h2>
        <p>Você se liga direto com cada pessoa. Se só uma falha, o problema é entre vocês dois.</p>
      </div>
      <button class="close" aria-label="Fechar" onclick={onclose}><Icon name="x" /></button>
    </header>

    {#if people.length === 0}
      <p class="empty">Ninguém mais no canal por enquanto.</p>
    {:else}
      <ul>
        {#each people as m (m.id)}
          {@const sample = samples[m.id]}
          {@const status = sample ? describeLink(sample) : null}
          <li>
            <Avatar id={m.id} name={m.name} avatar={m.avatar} size={40} speaking={call.speaking[m.id]} />
            <div class="text">
              <strong>{m.name}</strong>
              {#if status}
                <span class={`state ${status.tone}`}><span class="dot"></span>{status.title}</span>
                <small>{status.detail}</small>
              {:else}
                <span class="state warn"><span class="dot"></span>Medindo…</span>
              {/if}
            </div>
            {#if status?.canRetry}
              <button class="retry" disabled={retried === m.id} onclick={() => retry(m.id)}>
                {retried === m.id ? "Tentando…" : "Tentar de novo"}
              </button>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 20;
    display: flex;
    align-items: center;
    justify-content: center;
    background: rgba(6, 3, 5, 0.7);
  }
  .dialog {
    width: min(520px, calc(100% - 32px));
    max-height: calc(100vh - 48px);
    display: flex;
    flex-direction: column;
    border: 1px solid var(--line);
    border-radius: 14px;
    background: var(--side);
    overflow: hidden;
  }
  header {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    padding: 20px 24px 16px;
    border-bottom: 1px solid var(--line-soft);
  }
  header div {
    flex: 1;
  }
  h2 {
    margin: 0;
    font: 700 20px/1.2 var(--font-title);
  }
  header p,
  .empty {
    margin: 6px 0 0;
    color: var(--muted);
    font-size: 13px;
  }
  .empty {
    padding: 8px 24px 24px;
  }
  .close {
    display: flex;
    padding: 6px;
    border: 0;
    border-radius: 8px;
    background: transparent;
    color: var(--muted);
  }
  ul {
    margin: 0;
    padding: 8px 24px 16px;
    list-style: none;
    overflow-y: auto;
  }
  li {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 12px 0;
  }
  li + li {
    border-top: 1px solid var(--line-soft);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .text strong {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  small {
    color: var(--muted);
    font-size: 12px;
  }
  .state {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    font-weight: 600;
  }
  .dot {
    flex-shrink: 0;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: currentColor;
  }
  .good {
    color: var(--leaf);
  }
  .warn {
    color: var(--amber);
  }
  .bad {
    color: var(--pink-soft);
  }
  .retry {
    flex-shrink: 0;
    height: 34px;
    padding: 0 14px;
    border: 1px solid var(--line);
    border-radius: 99px;
    background: transparent;
    font-size: 13px;
    font-weight: 700;
  }
  .retry:disabled {
    opacity: 0.5;
  }
</style>
