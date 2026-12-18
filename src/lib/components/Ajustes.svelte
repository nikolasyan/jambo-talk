<script lang="ts">
  /** Ajustes de áudio e vídeo: microfone, saída de som, câmera e supressor. */
  import { onMount } from "svelte";

  import { commands } from "../api";
  import { CAM_PRESETS, QUALITIES, SCREEN_PRESETS, type Quality } from "../rtc/media";
  import { call } from "../stores/call.svelte";
  import { settings } from "../stores/settings.svelte";
  import { ui } from "../stores/ui.svelte";
  import { updates } from "../stores/updates.svelte";
  import { MIN_GROUP_CODE } from "../groupCode";
  import { shortcutFrom, shortcutFromMouse, shortcutLabel } from "../keys";
  import { profile } from "../stores/profile.svelte";
  import Icon from "./Icon.svelte";

  let { onclose }: { onclose: () => void } = $props();

  // Código do grupo: escondido por padrão, porque quem tem ele entra no grupo.
  let showCode = $state(false);
  let codeCopied = $state(false);
  let changingCode = $state(false);
  let newCode = $state("");
  let codeError = $state<string | null>(null);

  async function copyCode() {
    await navigator.clipboard.writeText(profile.groupCode ?? "").catch(() => {});
    codeCopied = true;
  }

  async function switchGroup(event: SubmitEvent) {
    event.preventDefault();
    if (newCode.trim().length < MIN_GROUP_CODE) return;
    codeError = null;
    try {
      await call.leave();
      await profile.setGroupCode(newCode);
      changingCode = false;
      newCode = "";
    } catch (e) {
      codeError = String(e);
    }
  }

  /** Esperando a pessoa apertar a tecla nova do apertar pra falar. */
  let recording = $state(false);

  /** Gravando: um botão lateral do mouse também vale. */
  function onMouse(e: MouseEvent) {
    if (!recording) return;
    const key = shortcutFromMouse(e);
    if (!key) return;
    e.preventDefault();
    recording = false;
    void call.setPttKey(key);
  }

  function onKey(e: KeyboardEvent) {
    if (!recording) {
      if (e.key === "Escape") onclose();
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") {
      recording = false;
      return;
    }
    const key = shortcutFrom(e);
    if (!key) return; // Só um Shift ou Ctrl: espera a tecla de verdade.
    recording = false;
    void call.setPttKey(key);
  }

  onMount(() => {
    void settings.refresh();
  });

  const label = (d: MediaDeviceInfo, i: number, what: string) => d.label || `${what} ${i + 1}`;
  const value = (v: string) => (v === "" ? null : v);
</script>

<svelte:window onkeydown={onKey} onmousedown={onMouse} />

<div class="backdrop" role="presentation" onclick={(e) => e.target === e.currentTarget && onclose()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-label="Ajustes" tabindex="-1">
    <header>
      <h2>Ajustes</h2>
      <button class="close" aria-label="Fechar" onclick={onclose}><Icon name="x" /></button>
    </header>

    <div class="group-code">
      <span class="caption">Código do grupo</span>
      <div class="code-row">
        <code>{showCode ? profile.groupCode : "•".repeat(16)}</code>
        <button class="small" onclick={() => (showCode = !showCode)}>{showCode ? "Esconder" : "Mostrar"}</button>
        <button class="small" onclick={copyCode}>{codeCopied ? "Copiado!" : "Copiar"}</button>
      </div>
      <span class="help">Mande só pra quem é da galera: quem tem o código entra no grupo.</span>
      {#if changingCode}
        <form class="code-row" onsubmit={switchGroup}>
          <input bind:value={newCode} placeholder="Código do outro grupo" autocomplete="off" spellcheck="false" />
          <button class="small" type="submit" disabled={newCode.trim().length < MIN_GROUP_CODE}>Entrar</button>
          <button class="small" type="button" onclick={() => (changingCode = false)}>Cancelar</button>
        </form>
        <span class="help">Você sai do grupo atual: canais e membros dele somem deste PC.</span>
        {#if codeError}<span class="error">{codeError}</span>{/if}
      {:else}
        <button class="link" onclick={() => (changingCode = true)}>Entrar em outro grupo</button>
      {/if}
    </div>

    <label>
      <span>Microfone</span>
      <select value={settings.micId ?? ""} onchange={(e) => call.setMic(value(e.currentTarget.value))}>
        <option value="">Padrão do Windows</option>
        {#each settings.devices.mics as d, i (d.deviceId)}
          {#if d.deviceId !== "default" && d.deviceId !== "communications"}
            <option value={d.deviceId}>{label(d, i, "Microfone")}</option>
          {/if}
        {/each}
      </select>
    </label>

    <label>
      <span>Saída de som</span>
      <select value={settings.speakerId ?? ""} onchange={(e) => call.setSpeaker(value(e.currentTarget.value))}>
        <option value="">Padrão do Windows</option>
        {#each settings.devices.speakers as d, i (d.deviceId)}
          {#if d.deviceId !== "default" && d.deviceId !== "communications"}
            <option value={d.deviceId}>{label(d, i, "Saída")}</option>
          {/if}
        {/each}
      </select>
    </label>

    <label>
      <span>Câmera</span>
      <select value={settings.camId ?? ""} onchange={(e) => call.setCam(value(e.currentTarget.value))}>
        <option value="">Padrão do Windows</option>
        {#each settings.devices.cams as d, i (d.deviceId)}
          <option value={d.deviceId}>{label(d, i, "Câmera")}</option>
        {/each}
      </select>
    </label>

    <div class="row">
      <label>
        <span>Qualidade da câmera</span>
        <select
          value={settings.camQuality}
          onchange={(e) => call.setCamQuality(e.currentTarget.value as Quality)}
        >
          {#each QUALITIES as q (q)}
            <option value={q}>{CAM_PRESETS[q].label} · {CAM_PRESETS[q].hint}</option>
          {/each}
        </select>
      </label>
      <label>
        <span>Qualidade da tela</span>
        <select
          value={settings.screenQuality}
          onchange={(e) => call.setScreenQuality(e.currentTarget.value as Quality)}
        >
          {#each QUALITIES as q (q)}
            <option value={q}>{SCREEN_PRESETS[q].label} · {SCREEN_PRESETS[q].hint}</option>
          {/each}
        </select>
      </label>
    </div>

    {#if !settings.devices.mics.some((d) => d.label)}
      <p class="hint">Os nomes dos aparelhos aparecem depois que você entra num canal pela primeira vez.</p>
    {/if}

    <label>
      <span>Volume do seu microfone · {Math.round(settings.micVolume * 100)}%</span>
      <input
        class="range"
        type="range"
        min="0"
        max="200"
        step="5"
        value={Math.round(settings.micVolume * 100)}
        oninput={(e) => call.setMicVolume(Number(e.currentTarget.value) / 100)}
      />
    </label>

    <fieldset>
      <legend>Modo de voz</legend>
      <label class="radio">
        <input
          type="radio"
          name="modo"
          checked={settings.voiceMode === "aberto"}
          onchange={() => call.setVoiceMode("aberto")}
        />
        <span>
          <strong>Microfone aberto</strong>
          <small>Todo mundo ouve quando você fala.</small>
        </span>
      </label>
      <label class="radio">
        <input
          type="radio"
          name="modo"
          checked={settings.voiceMode === "apertar"}
          onchange={() => call.setVoiceMode("apertar")}
        />
        <span>
          <strong>Apertar pra falar</strong>
          <small>O microfone só abre enquanto você segura a tecla, mesmo dentro do jogo.</small>
        </span>
      </label>
      {#if settings.voiceMode === "apertar"}
        <div class="key">
          <span>Tecla</span>
          <button class="keycap" class:recording onclick={() => (recording = !recording)}>
            {recording ? "Aperte a tecla ou o botão do mouse… (Esc cancela)" : shortcutLabel(settings.pttKey)}
          </button>
        </div>
        <p class="hint">
          Vale tecla ou botão lateral do mouse. O botão do mouse continua funcionando no jogo; já uma
          tecla fica só pro Jambo Talk enquanto você está num canal, então escolha uma que você não
          usa, como F8 ou uma do teclado numérico.
        </p>
      {/if}
    </fieldset>

    <label class="switch">
      <input
        type="checkbox"
        checked={settings.joinOnClick}
        onchange={(e) => {
          settings.joinOnClick = e.currentTarget.checked;
          settings.save();
        }}
      />
      <span>
        <strong>Entrar no canal com um clique</strong>
        <small>Clicar no nome do canal já conecta, sem o botão do centro.</small>
      </span>
    </label>

    <label class="switch">
      <input
        type="checkbox"
        checked={settings.animatedBackground}
        onchange={(e) => {
          settings.animatedBackground = e.currentTarget.checked;
          settings.save();
        }}
      />
      <span>
        <strong>Fundo animado</strong>
        <small>O fundo que se mexe e segue o mouse. Desligado, fica escuro e parado, mais leve.</small>
      </span>
    </label>

    <label class="switch">
      <input
        type="checkbox"
        checked={settings.fancyLoader}
        onchange={(e) => {
          settings.fancyLoader = e.currentTarget.checked;
          settings.save();
        }}
      />
      <span>
        <strong>Animação de carregamento</strong>
        <small>A Terra girando com um jambo em órbita enquanto conecta. Desligada, vira uma rodinha simples.</small>
      </span>
    </label>

    <label class="switch">
      <input
        type="checkbox"
        checked={settings.noiseSuppression}
        onchange={(e) => call.setNoiseSuppression(e.currentTarget.checked)}
      />
      <span>
        <strong>Supressor de ruído</strong>
        <small>Tira ventilador, teclado e barulho de fundo da sua voz (RNNoise).</small>
      </span>
    </label>

    <footer>
      <button
        class="ghost"
        onclick={() => {
          onclose();
          ui.showDiagnostics();
        }}
      >
        <Icon name="refresh" size={18} />
        Testar conexão
      </button>
      <button class="ghost" onclick={() => commands.logsOpen().catch((e) => console.warn(e))}>
        <Icon name="download" size={18} />
        Abrir pasta dos logs
      </button>
    </footer>

    <div class="updates">
      <div class="updates-text">
        <strong>Versão {updates.current ?? "…"}</strong>
        <span class="help">
          {#if updates.ready}
            A versão {updates.version} já foi baixada.
          {:else if updates.result === "procurando"}
            Procurando…
          {:else if updates.version}
            Baixando a versão {updates.version}… {Math.round(updates.progress * 100)}%
          {:else if updates.result === "atualizado"}
            Você já está na versão mais nova.
          {:else if updates.result === "falhou"}
            Não consegui conferir agora. Confira a internet e tente de novo.
          {:else}
            O app procura sozinho ao abrir e a cada 6 horas.
          {/if}
        </span>
      </div>
      {#if updates.ready}
        <button class="ghost" onclick={() => updates.installNow()} disabled={updates.installing}>
          {updates.installing ? "Instalando…" : "Reiniciar agora"}
        </button>
      {:else}
        <button
          class="ghost"
          onclick={() => updates.checkNow(true)}
          disabled={updates.result === "procurando" || !!updates.version}
        >
          <Icon name="refresh" size={18} />
          Procurar atualizações
        </button>
      {/if}
    </div>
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
    width: min(460px, calc(100% - 32px));
    max-height: calc(100vh - 48px);
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 16px;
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
  select {
    height: 42px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid #3b2630;
    background: var(--bg);
    color: var(--ink);
    font: inherit;
  }
  .row {
    display: grid;
    /* minmax(0, …): sem isso a coluna cresce até caber o texto da opção. */
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 12px;
  }
  .row label {
    min-width: 0;
  }
  select {
    width: 100%;
    min-width: 0;
    text-overflow: ellipsis;
  }
  .hint {
    margin: -4px 0 0;
    font-size: 12px;
    color: var(--muted);
  }
  .group-code {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px;
    border-radius: 10px;
    background: var(--raised);
  }
  .caption {
    font-size: 13px;
    font-weight: 600;
    color: var(--ink-soft);
  }
  .code-row {
    display: flex;
    align-items: center;
    gap: 8px;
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
  .small {
    flex-shrink: 0;
    height: 32px;
    padding: 0 12px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--side);
    font-size: 12px;
    font-weight: 700;
  }
  .small:disabled {
    opacity: 0.5;
  }
  .help {
    color: var(--muted);
    font-size: 12px;
  }
  .error {
    color: var(--pink-soft);
    font-size: 12px;
  }
  .link {
    align-self: flex-start;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--pink-soft);
    text-decoration: underline;
    font-size: 12px;
  }
  .range {
    accent-color: var(--jambo);
  }
  fieldset {
    margin: 0;
    padding: 12px;
    border: 1px solid var(--line-soft);
    border-radius: 10px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  legend {
    padding: 0 6px;
    font-size: 13px;
    font-weight: 600;
    color: var(--ink-soft);
  }
  .radio {
    flex-direction: row;
    align-items: flex-start;
    gap: 12px;
    cursor: pointer;
  }
  .radio input {
    width: 18px;
    height: 18px;
    margin-top: 2px;
    accent-color: var(--jambo);
  }
  .radio span {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .radio small {
    font-weight: 400;
    color: var(--muted);
  }
  .key {
    display: flex;
    align-items: center;
    gap: 12px;
    font-size: 13px;
    font-weight: 600;
  }
  .keycap {
    min-width: 120px;
    height: 36px;
    padding: 0 14px;
    border: 1px solid var(--line);
    border-bottom-width: 3px;
    border-radius: 8px;
    background: var(--bg);
    font-weight: 700;
  }
  .keycap.recording {
    border-color: var(--jambo);
    color: var(--pink-soft);
  }
  .switch {
    flex-direction: row;
    align-items: flex-start;
    gap: 12px;
    padding: 12px;
    border-radius: 10px;
    background: var(--raised);
    cursor: pointer;
  }
  .switch input {
    width: 18px;
    height: 18px;
    margin-top: 2px;
    accent-color: var(--jambo);
  }
  .switch span {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .switch small {
    font-weight: 400;
    color: var(--muted);
  }
  footer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
  }
  .ghost {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 40px;
    padding: 0 16px;
    border-radius: 99px;
    border: 1px solid var(--line);
    background: transparent;
    font-weight: 700;
  }
  .updates {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px;
    border-radius: 10px;
    background: var(--raised);
  }
  .updates-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .updates .ghost:disabled {
    opacity: 0.5;
  }
</style>
