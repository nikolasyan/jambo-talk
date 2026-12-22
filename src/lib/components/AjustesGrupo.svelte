<script lang="ts">
  /** Aba Grupo dos Ajustes: o código do grupo, trocar de grupo e criar outro. */
  import { MIN_GROUP_CODE, newGroupCode } from "../groupCode";
  import { call } from "../stores/call.svelte";
  import { group } from "../stores/group.svelte";
  import { profile } from "../stores/profile.svelte";
  import { ui } from "../stores/ui.svelte";
  import Icon from "./Icon.svelte";

  let { onclose }: { onclose: () => void } = $props();

  // Código do grupo: escondido por padrão, porque quem tem ele entra no grupo.
  let showCode = $state(false);
  let codeCopied = $state(false);
  let copyFailed = $state(false);
  let groupAction = $state<"entrar" | "criar" | null>(null);
  let newCode = $state("");
  let codeError = $state<string | null>(null);
  let codeDone = $state<string | null>(null);

  async function copyCode() {
    try {
      await navigator.clipboard.writeText(profile.groupCode ?? "");
      codeCopied = true;
      copyFailed = false;
    } catch (e) {
      console.warn("[ajustes] copiar", e);
      copyFailed = showCode = true;
    }
  }

  function openGroupAction(action: "entrar" | "criar" | null) {
    groupAction = action;
    newCode = "";
    codeError = null;
    codeDone = null;
  }

  async function useCode(code: string, done: string) {
    codeError = null;
    codeDone = null;
    try {
      const same = code.trim() === profile.groupCode;
      if (!same) await call.leave();
      await profile.setGroupCode(code);
      openGroupAction(null);
      codeCopied = false;
      codeDone = same ? "Você já estava neste grupo. Recomecei a busca pela galera." : done;
    } catch (e) {
      codeError = String(e);
    }
  }

  async function switchGroup(event: SubmitEvent) {
    event.preventDefault();
    if (newCode.trim().length < MIN_GROUP_CODE) return;
    await useCode(
      newCode,
      "Pronto, procurando a galera desse grupo. Se ninguém aparecer, confira se o código é igual ao deles.",
    );
  }

  async function createGroup() {
    await useCode(newGroupCode(), "Grupo criado. Copie o código e mande pra galera.");
    if (!codeError) showCode = true;
  }
</script>

<div class="box">
  <span class="caption">Código do grupo</span>
  <div class="code-row">
    <code>{showCode ? profile.groupCode : "•".repeat(16)}</code>
    <button class="small" onclick={() => (showCode = !showCode)}>
      {showCode ? "Esconder" : "Mostrar"}
    </button>
    <button class="small" onclick={copyCode}>{codeCopied ? "Copiado!" : "Copiar"}</button>
  </div>
  <span class="help">Mande só pra quem é da galera: quem tem o código entra no grupo.</span>
  {#if copyFailed}
    <span class="error" role="alert">Não consegui copiar. Selecione o código e aperte Ctrl+C.</span>
  {/if}
  {#if codeDone}<span class="done" role="status">{codeDone}</span>{/if}
</div>

{#if groupAction === "entrar"}
  <form class="box" onsubmit={switchGroup}>
    <span class="caption">Entrar em outro grupo</span>
    <div class="code-row">
      <input
        bind:value={newCode}
        placeholder="Cole aqui o código do grupo"
        aria-label="Código do outro grupo"
        autocomplete="off"
        spellcheck="false"
      />
      <button class="small" type="submit" disabled={newCode.trim().length < MIN_GROUP_CODE}>Entrar</button>
      <button class="small" type="button" onclick={() => openGroupAction(null)}>Cancelar</button>
    </div>
    <span class="help">
      Você sai do grupo {group.name}: canais e membros dele somem deste PC. Pra voltar, é só usar o código dele de novo.
    </span>
    {#if codeError}<span class="error" role="alert">{codeError}</span>{/if}
  </form>
{:else if groupAction === "criar"}
  <div class="box">
    <span class="caption">Criar um grupo novo?</span>
    <span class="help">
      Você sai do grupo {group.name}, e canais e membros dele somem deste PC. Se quiser voltar depois, copie o código atual antes.
    </span>
    <div class="code-row">
      <button class="small main" onclick={createGroup}>Criar grupo</button>
      <button class="small" onclick={() => openGroupAction(null)}>Cancelar</button>
    </div>
    {#if codeError}<span class="error" role="alert">{codeError}</span>{/if}
  </div>
{:else}
  <div class="actions">
    <button class="ghost" onclick={() => openGroupAction("criar")}>
      <Icon name="plus" size={18} />
      Criar grupo novo
    </button>
    <button class="ghost" onclick={() => openGroupAction("entrar")}>
      <Icon name="users" size={18} />
      Entrar em outro grupo
    </button>
    <button
      class="ghost"
      onclick={() => {
        ui.showStart();
        onclose();
      }}
    >
      <Icon name="chevron-left" size={18} />
      Voltar pra tela inicial
    </button>
  </div>
{/if}

<style>
  .caption {
    font-size: 13px;
    font-weight: 600;
    color: var(--ink-soft);
  }
  .code-row code,
  .code-row input {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: ui-monospace, "Cascadia Mono", Consolas, monospace;
    font-size: 13px;
  }
  .code-row input {
    height: 36px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid #3b2630;
    background: var(--bg);
    color: var(--ink);
  }
  .small.main {
    border-color: var(--jambo);
    background: var(--jambo);
    color: #fff;
  }
  .done {
    color: var(--leaf);
    font-size: 12px;
  }
</style>
