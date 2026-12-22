<script lang="ts">
  /**
   * Primeira vez: código do grupo, foto e nome. Sem conta, sem senha.
   *
   * O código não vem no app (ADR 0010): quem cria o grupo gera um aqui e
   * manda pra galera, e cada um cola o seu. Quem já tinha nome mas ainda não
   * tinha código (versões antigas) cai aqui também, com o nome já preenchido.
   *
   * Também é a "tela inicial" de Ajustes: quem já está num grupo volta aqui
   * pra trocar nome, foto ou grupo.
   */
  import Brand from "../lib/components/Brand.svelte";
  import Icon from "../lib/components/Icon.svelte";
  import Noise from "../lib/components/Noise.svelte";
  import { MIN_GROUP_CODE, newGroupCode } from "../lib/groupCode";
  import { avatarFromFile } from "../lib/image";
  import { call } from "../lib/stores/call.svelte";
  import { profile } from "../lib/stores/profile.svelte";
  import { ui } from "../lib/stores/ui.svelte";

  // Começa com o que já estiver salvo (quem só falta o código).
  let name = $state(profile.name ?? "");
  let avatar = $state<string | null>(profile.avatar);
  let code = $state(profile.groupCode ?? "");
  let created = $state(false);
  let copied = $state(false);
  const codeOk = $derived(code.trim().length >= MIN_GROUP_CODE);
  /** Já está num grupo: dá pra voltar sem mudar nada. */
  const returning = $derived(!!profile.name && !!profile.groupCode);
  const switching = $derived(returning && code.trim() !== profile.groupCode);

  function create() {
    code = newGroupCode();
    created = true;
    copied = false;
  }

  async function copy() {
    error = null;
    try {
      await navigator.clipboard.writeText(code.trim());
      copied = true;
    } catch (e) {
      console.warn("[entrar] copiar", e);
      error = "Não consegui copiar. Selecione o código e aperte Ctrl+C.";
    }
  }
  let saving = $state(false);
  let error = $state<string | null>(null);

  async function pick(event: Event) {
    const file = (event.currentTarget as HTMLInputElement).files?.[0];
    if (!file) return;
    error = null;
    try {
      avatar = await avatarFromFile(file);
    } catch {
      error = "Não consegui abrir essa imagem. Tenta outra?";
    }
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!name.trim() || !codeOk || saving) return;
    saving = true;
    error = null;
    try {
      // Primeira vez ou grupo novo: testa a conexão antes de ir pros canais.
      const test = !returning || switching;
      if (switching) await call.leave();
      await profile.setGroupCode(code);
      await profile.save(name, avatar);
      if (test) ui.showDiagnostics();
      else ui.showChannels();
    } catch (e) {
      error = String(e);
    } finally {
      saving = false;
    }
  }
</script>

<main class="screen">
  <Noise />
  <div class="scroll">
  <form class="card" onsubmit={submit}>
    {#if returning}
      <button type="button" class="back" onclick={() => ui.showChannels()}>
        <Icon name="chevron-left" size={18} />
        Voltar
      </button>
    {/if}
    <Brand size={40} stacked />
    <div class="intro">
      <h1>Como a galera vai te ver?</h1>
      <p>Escolha uma foto, um nome e o código do grupo. Sem conta, sem senha.</p>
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

    <div class="field">
      <label for="codigo">Código do grupo</label>
      <div class="code-row">
        <input
          id="codigo"
          type="text"
          placeholder="Cole aqui o código que a galera te mandou"
          autocomplete="off"
          spellcheck="false"
          bind:value={code}
          oninput={() => (created = false)}
        />
        {#if created}
          <button type="button" class="small" onclick={copy}>{copied ? "Copiado!" : "Copiar"}</button>
        {/if}
      </div>
      {#if created}
        <span class="help">Código novo criado. Copie e mande pra galera pelo WhatsApp: quem tiver ele entra no grupo.</span>
      {:else}
        <button type="button" class="create" onclick={create}>
          <Icon name="plus" size={18} />
          Criar um grupo novo
        </button>
        <span class="help">Recebeu um código da galera? Cole no campo. Se é você quem está montando o grupo, crie um novo.</span>
      {/if}
      {#if switching}
        <span class="warn">
          Ao entrar, você sai do grupo atual: canais e membros dele somem deste PC. Pra voltar, é só usar o código dele de novo.
        </span>
      {/if}
    </div>

    <button class="primary" type="submit" disabled={!name.trim() || !codeOk || saving}>
      {saving ? "Entrando…" : returning && !switching ? "Salvar" : "Entrar"}
    </button>

    <p class="note">Fica salvo só no seu computador. Da próxima vez, o app já abre direto nos canais.</p>
  </form>
  </div>
</main>

<style>
  /* O fundo animado fica parado cobrindo a janela; só o conteúdo rola por
     cima dele quando a janela é baixa. A margem automática do cartão
     centraliza sem cortar o topo. */
  .screen {
    position: relative;
    height: 100%;
    overflow: hidden;
  }
  .scroll {
    position: absolute;
    inset: 0;
    overflow-y: auto;
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding: 48px 24px;
  }
  .card {
    margin: auto 0;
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
  .code-row {
    display: flex;
    gap: 8px;
  }
  .code-row input {
    flex: 1;
    min-width: 0;
    font-family: ui-monospace, "Cascadia Mono", Consolas, monospace;
    font-size: 14px;
  }
  /* O código fica em fonte de máquina de escrever; o texto de exemplo, não. */
  .code-row input::placeholder {
    font-family: var(--font-body);
  }
  .small {
    height: 44px;
    padding: 0 14px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--raised);
    font-weight: 700;
  }
  .help {
    color: var(--muted);
    font-size: 12px;
  }
  .create,
  .back {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    border: 1px solid var(--line);
    border-radius: 99px;
    background: transparent;
    font-weight: 700;
  }
  .create {
    height: 42px;
  }
  .back {
    position: absolute;
    top: 16px;
    left: 16px;
    height: 34px;
    padding: 0 14px 0 8px;
    color: var(--muted);
    font-size: 13px;
  }
  .warn {
    color: var(--amber);
    font-size: 12px;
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
