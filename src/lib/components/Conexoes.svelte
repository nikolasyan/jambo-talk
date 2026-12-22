<script lang="ts">
  /**
   * A sua conexão com cada pessoa do canal: uma linha por amigo, com o estado,
   * o atraso, a perda e o motivo provável quando não conecta. Só mostra as suas
   * conexões, não as que os outros têm entre si. "Ver números" abre as medidas ao
   * vivo, as mesmas do registro de desempenho.
   */
  import { onMount } from "svelte";

  import { commands, type AppUsage } from "../api";
  import { describeLink, type LinkSample } from "../rtc/linkStatus";
  import { LinkMeter, type LinkNumbers } from "../rtc/metrics";
  import { describeNumbers } from "../rtc/numbersText";
  import { call } from "../stores/call.svelte";
  import { group } from "../stores/group.svelte";
  import Avatar from "./Avatar.svelte";
  import Dialog from "./Dialog.svelte";

  let { onclose }: { onclose: () => void } = $props();

  const REFRESH_MS = 2000;

  let samples = $state.raw<Record<string, LinkSample>>({});
  let details = $state(false);
  let numbers = $state.raw<Record<string, LinkNumbers>>({});
  let usage = $state.raw<AppUsage | null>(null);
  /** Medidores só daqui: os do registro contam de 10 em 10 s. */
  let meters = new Map<string, LinkMeter>();
  let busy = false;

  /** Em quem acabou de clicar "Tentar de novo". */
  let retried = $state<string | null>(null);

  const people = $derived(
    call.channel ? group.inChannel(call.channel).filter((m) => !m.isMe) : [],
  );

  // A chamada acabou (o canal foi apagado, por exemplo): nada mais pra mostrar.
  $effect(() => {
    if (!call.channel) onclose();
  });

  async function refresh() {
    // Uma medida por vez, mesmo com o PC engasgado.
    if (busy) return;
    busy = true;
    try {
      samples = await call.measureLinks();
      if (!details) return;
      [numbers, usage] = await Promise.all([call.linkNumbers(meters), commands.appUsage().catch(() => null)]);
    } finally {
      busy = false;
    }
  }

  function toggleDetails() {
    details = !details;
    // O tempo fechado não pode entrar na primeira conta.
    meters = new Map();
    numbers = {};
    usage = null;
    void refresh();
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

<Dialog
  title="Suas conexões"
  subtitle="Você se liga direto com cada pessoa. Se só uma falha, o problema é entre vocês dois."
  width={520}
  {onclose}
>
  {#if people.length === 0}
    <p class="empty">Ninguém mais no canal por enquanto.</p>
  {:else}
    <ul>
      {#each people as m (m.id)}
        {@const sample = samples[m.id]}
        {@const status = sample ? describeLink(sample) : null}
        {@const rows = details && numbers[m.id] ? describeNumbers(numbers[m.id]) : []}
        <li>
          <Avatar id={m.id} name={m.name} avatar={m.avatar} size={40} speaking={call.speaking[m.id]} />
          <div class="text">
            <strong>{m.name}</strong>
            {#if status}
              <span class={`state ${status.tone}`}><span class="dot"></span>{status.title}</span>
              <small>{status.detail}</small>
              {#if rows.length}
                <dl>
                  {#each rows as row, i (i)}
                    <dt>{row.label}</dt>
                    <dd>{row.text}</dd>
                  {/each}
                </dl>
              {/if}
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
    <footer>
      <span aria-live="off">
        {#if usage}
          Jambo Talk neste PC: {usage.cpu === null ? "medindo o processador" : `${String(usage.cpu).replace(".", ",")}% do processador`}
          · {usage.memoriaMb} MB de memória
        {/if}
      </span>
      <button class="retry" aria-expanded={details} onclick={toggleDetails}>
        {details ? "Esconder números" : "Ver números"}
      </button>
    </footer>
  {/if}
</Dialog>

<style>
  .empty {
    margin: 6px 0 0;
    padding: 8px 24px 24px;
    color: var(--muted);
    font-size: 13px;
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
  li:has(dl) {
    align-items: flex-start;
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
  dl {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 4px 12px;
    margin: 8px 0 0;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
  }
  footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    padding: 12px 24px 18px;
    border-top: 1px solid var(--line-soft);
    color: var(--muted);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
  footer .retry {
    color: var(--ink);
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
