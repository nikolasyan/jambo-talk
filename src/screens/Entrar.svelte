<script lang="ts">
  /** Primeira vez: escolher foto e nome. Sem conta, sem senha. */
  import Brand from "../lib/components/Brand.svelte";
  import Icon from "../lib/components/Icon.svelte";
  import Noise from "../lib/components/Noise.svelte";
  import { avatarFromFile } from "../lib/image";
  import { profile } from "../lib/stores/profile.svelte";
  import { ui } from "../lib/stores/ui.svelte";

  let name = $state("");
  let avatar = $state<string | null>(null);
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
      await profile.save(name, avatar);
      // Primeira vez: testa a conexão antes de ir pros canais.
      ui.showDiagnostics();
    } catch (e) {
      error = String(e);
    } finally {
      saving = false;
    }
  }
</script>

<main class="screen">
  <Noise />
  <form class="card" onsubmit={submit}>
    <Brand size={40} stacked />
    <div class="intro">
      <h1>Como a galera vai te ver?</h1>
      <p>Escolha uma foto e um nome. Sem conta, sem senha.</p>
    </div>

    <label class="photo">
      <input type="file" accept="image/*" onchange={pick} class="sr-only" />
      {#if avatar}
        <img src={avatar} alt="Sua foto" />
      {:else}
        <Icon name="image-plus" size={32} />
      {/if}
      <span class="sr-only">Escolher foto</span>
    </label>
    <span class="hint">Clique pra escolher uma imagem</span>

    <div class="field">
      <label for="nome">Seu nome</label>
      <input
        id="nome"
        type="text"
        maxlength="32"
        placeholder="Como te chamam no grupo"
        autocomplete="nickname"
        bind:value={name}
      />
    </div>

    {#if error}<p class="error" role="alert">{error}</p>{/if}

    <button class="primary" type="submit" disabled={!name.trim() || saving}>
      {saving ? "Entrando…" : "Entrar"}
    </button>

    <p class="note">Fica salvo só no seu computador. Da próxima vez, o app já abre direto nos canais.</p>
  </form>
</main>

<style>
  .screen {
    position: relative;
    height: 100%;
    overflow: hidden;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 48px 24px;
  }
  .card {
    position: relative;
    width: 100%;
    max-width: 440px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 22px;
    padding: 40px 32px;
    background: var(--side);
    border: 1px solid var(--line-soft);
    border-radius: 16px;
    text-align: center;
  }
  .intro {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  h1 {
    margin: 0;
    font: 700 26px/1.2 var(--font-title);
    letter-spacing: -0.02em;
  }
  .intro p {
    margin: 0;
    color: var(--muted);
    font-size: 15px;
  }
  .photo {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 112px;
    height: 112px;
    border-radius: 50%;
    background: var(--raised);
    border: 2px dashed #5c3a40;
    color: var(--muted);
    cursor: pointer;
    overflow: hidden;
  }
  .photo:focus-within {
    outline: 2px solid var(--pink);
    outline-offset: 2px;
  }
  .photo img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .hint {
    margin-top: -12px;
    color: var(--muted);
    font-size: 13px;
  }
  .field {
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: 8px;
    text-align: left;
  }
  .field label {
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
  .field input::placeholder {
    color: var(--faint);
  }
  .primary {
    width: 100%;
    height: 48px;
    border: 0;
    border-radius: 99px;
    background: var(--jambo);
    color: #fff;
    font-weight: 700;
    font-size: 15px;
  }
  .primary:disabled {
    opacity: 0.55;
  }
  .error {
    margin: 0;
    color: var(--pink-soft);
    font-size: 13px;
  }
  .note {
    margin: 0;
    color: var(--muted);
    font-size: 12px;
  }
</style>
