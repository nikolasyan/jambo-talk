<script lang="ts">
  /** Trocar o próprio nome e foto. A galera recebe no próximo aviso de presença. */
  import { untrack } from "svelte";

  import { avatarFromFile } from "../image";
  import { profile } from "../stores/profile.svelte";
  import Avatar from "./Avatar.svelte";
  import Icon from "./Icon.svelte";

  let { onclose }: { onclose: () => void } = $props();

  // Começa com o que está salvo; depois vale o que a pessoa mexer.
  let name = $state(untrack(() => profile.name ?? ""));
  let avatar = $state(untrack(() => profile.avatar));
  let saving = $state(false);
  let error = $state<string | null>(null);

  async function pick(event: Event) {
    const file = (event.currentTarget as HTMLInputElement).files?.[0];
    if (!file) return;
    try {
      avatar = await avatarFromFile(file);
    } catch {
      error = "Não consegui abrir essa imagem. Tenta outra?";
    }
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!name.trim() || saving) return;
    saving = true;
    error = null;
    try {
      await profile.save(name.trim(), avatar);
      onclose();
    } catch (e) {
      error = String(e);
    } finally {
      saving = false;
    }
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />

<div class="backdrop" role="presentation" onclick={(e) => e.target === e.currentTarget && onclose()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-label="Seu perfil" tabindex="-1">
    <form onsubmit={submit}>
      <header>
        <h2>Seu perfil</h2>
        <button type="button" class="close" aria-label="Fechar" onclick={onclose}><Icon name="x" /></button>
      </header>

      <label class="photo" title="Trocar a foto">
        <input type="file" accept="image/*" onchange={pick} class="sr-only" />
        <Avatar id={profile.id} name={name || "?"} {avatar} size={96} ground="var(--side)" />
        <span class="badge"><Icon name="image-plus" size={16} /></span>
        <span class="sr-only">Trocar a foto</span>
      </label>
      <div class="photo-actions">
        <span>Clique na foto pra trocar</span>
        {#if avatar}
          <button type="button" class="link" onclick={() => (avatar = null)}>Tirar a foto</button>
        {/if}
      </div>

      <label class="field">
        <span>Seu nome</span>
        <input bind:value={name} maxlength="32" autocomplete="nickname" />
      </label>

      {#if error}<p class="error" role="alert">{error}</p>{/if}

      <footer>
        <button type="button" class="ghost" onclick={onclose}>Cancelar</button>
        <button type="submit" class="primary" disabled={!name.trim() || saving}>
          {saving ? "Salvando…" : "Salvar"}
        </button>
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
    width: min(400px, calc(100% - 32px));
  }
  form {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 14px;
    padding: 24px;
    border-radius: 14px;
    background: var(--side);
    border: 1px solid var(--line);
  }
  header {
    align-self: stretch;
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
  .photo {
    position: relative;
    cursor: pointer;
    border-radius: 50%;
  }
  .photo:focus-within {
    outline: 2px solid var(--pink);
    outline-offset: 3px;
  }
  .badge {
    position: absolute;
    right: 0;
    bottom: 0;
    width: 32px;
    height: 32px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    background: var(--jambo);
    color: #fff;
    border: 3px solid var(--side);
  }
  .photo-actions {
    display: flex;
    gap: 12px;
    color: var(--muted);
    font-size: 12px;
  }
  .link {
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--pink-soft);
    text-decoration: underline;
    font-size: inherit;
  }
  .field {
    align-self: stretch;
    display: flex;
    flex-direction: column;
    gap: 8px;
    font-size: 13px;
    font-weight: 600;
    color: var(--ink-soft);
  }
  .field input {
    height: 44px;
    padding: 0 14px;
    border-radius: 8px;
    border: 1px solid #3b2630;
    background: var(--bg);
    color: var(--ink);
    font: inherit;
    font-size: 15px;
  }
  .error {
    margin: 0;
    color: var(--pink-soft);
    font-size: 13px;
  }
  footer {
    align-self: stretch;
    display: flex;
    justify-content: flex-end;
    gap: 10px;
  }
  .ghost,
  .primary {
    height: 40px;
    padding: 0 18px;
    border-radius: 99px;
    font-weight: 700;
  }
  .ghost {
    border: 1px solid var(--line);
    background: transparent;
  }
  .primary {
    border: 0;
    background: var(--jambo);
    color: #fff;
  }
  .primary:disabled {
    opacity: 0.55;
  }
</style>
