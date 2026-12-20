<script lang="ts">
  /**
   * Janelinha pra digitar um nome: criar ou renomear canal, renomear o grupo.
   * Pode ter um botão de apagar.
   */
  import { untrack } from "svelte";

  import Dialog from "./Dialog.svelte";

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

<Dialog {title} width={420} compact {onclose}>
  <form onsubmit={submit}>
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
</Dialog>

<style>
  form {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 14px 24px 24px;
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
