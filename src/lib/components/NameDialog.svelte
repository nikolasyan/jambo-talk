<script lang="ts">
  /**
   * Janelinha pra digitar um nome: criar ou renomear canal, renomear o grupo.
   * Pode ter um botão de apagar.
   */
  import { untrack } from "svelte";

  import Icon from "./Icon.svelte";

  type Props = {
    title: string;
    label: string;
    initial?: string;
    confirm: string;
    onsave: (name: string) => Promise<void>;
    onclose: () => void;
    /** Se vier, mostra o botão de apagar. */
    ondelete?: () => Promise<void>;
    deleteLabel?: string;
  };
  let {
    title,
    label,
    initial = "",
    confirm,
    onsave,
    onclose,
    ondelete,
    deleteLabel = "Apagar",
  }: Props = $props();

  // Só o valor inicial: depois quem manda é o que a pessoa digita.
  let name = $state(untrack(() => initial));
  let busy = $state(false);
  let error = $state<string | null>(null);
  let confirmingDelete = $state(false);
  let input: HTMLInputElement | undefined = $state();

  $effect(() => {
    input?.focus();
    input?.select();
  });

  async function run(action: () => Promise<void>) {
    busy = true;
    error = null;
    try {
      await action();
      onclose();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!name.trim() || busy) return;
    void run(() => onsave(name.trim()));
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />

<div class="backdrop" role="presentation" onclick={(e) => e.target === e.currentTarget && onclose()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-label={title} tabindex="-1">
  <form onsubmit={submit}>
    <header>
      <h2>{title}</h2>
      <button type="button" class="close" aria-label="Fechar" onclick={onclose}><Icon name="x" /></button>
    </header>
    <label>
      <span>{label}</span>
      <input bind:this={input} bind:value={name} maxlength="32" />
    </label>
    <p class="hint">Muda pra todo mundo do grupo.</p>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    <footer>
      {#if ondelete}
        {#if confirmingDelete}
          <button type="button" class="danger" disabled={busy} onclick={() => run(ondelete)}>
            Apagar mesmo
          </button>
        {:else}
          <button type="button" class="ghost danger-text" onclick={() => (confirmingDelete = true)}>
            {deleteLabel}
          </button>
        {/if}
      {/if}
      <span class="grow"></span>
      <button type="button" class="ghost" onclick={onclose}>Cancelar</button>
      <button type="submit" class="primary" disabled={!name.trim() || busy}>{confirm}</button>
    </footer>
  </form>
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
    width: min(420px, calc(100% - 32px));
  }
  form {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 24px;
    border-radius: 14px;
    background: var(--side);
    border: 1px solid var(--line);
  }
  header {
    display: flex;
    align-items: center;
  }
  h2 {
    flex: 1;
    margin: 0;
    font: 700 20px/1.2 var(--font-title);
  }
  .close {
    border: 0;
    background: transparent;
    color: var(--muted);
    display: flex;
    padding: 6px;
    border-radius: 8px;
  }
  label {
    display: flex;
    flex-direction: column;
    gap: 8px;
    font-size: 13px;
    font-weight: 600;
    color: var(--ink-soft);
  }
  input {
    height: 44px;
    padding: 0 14px;
    border-radius: 8px;
    border: 1px solid #3b2630;
    background: var(--bg);
    color: var(--ink);
    font: inherit;
    font-size: 15px;
  }
  .hint {
    margin: -6px 0 0;
    color: var(--muted);
    font-size: 12px;
  }
  .error {
    margin: 0;
    color: var(--pink-soft);
    font-size: 13px;
  }
  footer {
    display: flex;
    gap: 10px;
    align-items: center;
  }
  .grow {
    flex: 1;
  }
  button.ghost,
  button.primary,
  button.danger {
    height: 40px;
    padding: 0 16px;
    border-radius: 99px;
    font-weight: 700;
  }
  .ghost {
    border: 1px solid var(--line);
    background: transparent;
  }
  .danger-text {
    color: var(--pink-soft);
  }
  .primary {
    border: 0;
    background: var(--jambo);
    color: #fff;
  }
  .primary:disabled {
    opacity: 0.55;
  }
  .danger {
    border: 0;
    background: var(--mute-bg);
    color: var(--pink-soft);
  }
</style>
