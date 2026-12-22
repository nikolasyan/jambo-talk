<script lang="ts">
  /**
   * Aba Áudio dos Ajustes: microfone, saída de som e modo de voz. Mexe na
   * cópia que espera o "Aplicar"; testar microfone e som é na hora.
   */
  import type { Snippet } from "svelte";

  import { shortcutFrom, shortcutFromMouse, shortcutLabel } from "../keys";
  import { playTestSound } from "../rtc/speaker";
  import type { SettingsErrors } from "../stores/call.svelte";
  import { GATE_MAX, GATE_MIN, settings, type Saved } from "../stores/settings.svelte";
  import MicTest from "./MicTest.svelte";

  type Props = {
    draft: Saved;
    errors: SettingsErrors;
    /** Campos iguais aos das outras abas, desenhados pelos Ajustes. */
    device: Snippet<[title: string, key: "micId" | "speakerId", list: MediaDeviceInfo[], what: string]>;
    toggle: Snippet<[key: "noiseSuppression" | "cutQuiet" | "channelSounds" | "touchSounds", title: string, text: string]>;
    onchange: () => void;
  };
  let { draft = $bindable(), errors, device, toggle, onchange }: Props = $props();

  // ——— Tecla do apertar pra falar ———

  /** Esperando a pessoa apertar a tecla nova. */
  let recording = $state(false);

  function setKey(key: string) {
    recording = false;
    draft.pttKey = key;
    onchange();
  }

  /** Gravando: um botão lateral do mouse também vale. */
  function onMouse(e: MouseEvent) {
    if (!recording) return;
    const key = shortcutFromMouse(e);
    if (!key) return;
    e.preventDefault();
    setKey(key);
  }

  /** Gravando, a tecla é só daqui: nem o Esc chega na janelinha. */
  function onKey(e: KeyboardEvent) {
    if (!recording) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") {
      recording = false;
      return;
    }
    const key = shortcutFrom(e);
    if (key) setKey(key); // Só um Shift ou Ctrl: espera a tecla de verdade.
  }

  // ——— Teste da saída de som ———

  let playing = $state(false);
  let soundError = $state<string | null>(null);

  async function testSound() {
    playing = true;
    soundError = null;
    try {
      await playTestSound(draft.speakerId);
    } catch (e) {
      console.warn("[ajustes] teste do som", e);
      soundError = "O som não saiu. Veja se a saída está conectada e sem mudo no Windows, e teste de novo.";
    } finally {
      playing = false;
    }
  }
</script>

<svelte:window onkeydowncapture={onKey} onmousedown={onMouse} />

{@render device("Microfone", "micId", settings.devices.mics, "Microfone")}
<MicTest
  micId={draft.micId}
  suppress={draft.noiseSuppression}
  gate={draft.cutQuiet ? draft.gateThreshold : null}
/>

<label>
  <span>Volume do seu microfone · {Math.round(draft.micVolume * 100)}%</span>
  <input
    class="range"
    type="range"
    min="0"
    max="200"
    step="5"
    value={Math.round(draft.micVolume * 100)}
    oninput={(e) => {
      draft.micVolume = Number(e.currentTarget.value) / 100;
      onchange();
    }}
  />
</label>

{@render toggle(
  "noiseSuppression",
  "Supressor de ruído",
  "Tira ventilador, teclado e barulho de fundo da sua voz (RNNoise).",
)}
{@render toggle(
  "cutQuiet",
  "Cortar sons baixos",
  "Fecha o microfone quando o som é baixo demais pra ser fala, como mastigação. Desligado, ele capta tudo.",
)}
{#if draft.cutQuiet}
  <label class="indent">
    <span>Cortar o que ficar abaixo de</span>
    <input
      class="range"
      type="range"
      min={GATE_MIN}
      max={GATE_MAX}
      step="1"
      bind:value={draft.gateThreshold}
      oninput={onchange}
    />
    <span class="ends"><small>Corta pouco</small><small>Corta muito</small></span>
    <span class="help">
      Aperte "Testar microfone" e deixe o risco acima dos barulhos e abaixo da sua voz. Se o começo das frases sumir, corte menos.
    </span>
  </label>
{/if}

{@render device("Saída de som", "speakerId", settings.devices.speakers, "Saída")}
<div class="code-row">
  <button class="small" onclick={testSound} disabled={playing}>
    {playing ? "Tocando…" : "Testar som"}
  </button>
  {#if soundError}
    <span class="error" role="alert">{soundError}</span>
  {:else}
    <span class="help">Toca na saída escolhida aqui em cima, antes mesmo de aplicar.</span>
  {/if}
</div>
{@render toggle(
  "channelSounds",
  "Som de entrada e saída",
  "Toca um aviso curto quando alguém entra ou sai do canal em que você está.",
)}
{@render toggle(
  "touchSounds",
  "Sons de interação",
  "Sons curtos ao ligar e desligar coisas, ao abrir uma tela e quando alguém começa ou para de ver a sua.",
)}

<fieldset>
  <legend>Modo de voz</legend>
  <label class="radio">
    <input type="radio" name="modo" value="aberto" bind:group={draft.voiceMode} {onchange} />
    <span>
      <strong>Microfone aberto</strong>
      <small>Todo mundo ouve quando você fala.</small>
    </span>
  </label>
  <label class="radio">
    <input type="radio" name="modo" value="apertar" bind:group={draft.voiceMode} {onchange} />
    <span>
      <strong>Apertar pra falar</strong>
      <small>O microfone só abre enquanto você segura a tecla, mesmo dentro do jogo.</small>
    </span>
  </label>
  {#if draft.voiceMode === "apertar"}
    <div class="key">
      <span>Tecla</span>
      <button class="keycap" class:recording onclick={() => (recording = !recording)}>
        {recording ? "Aperte a tecla ou o botão do mouse… (Esc cancela)" : shortcutLabel(draft.pttKey)}
      </button>
    </div>
    {#if errors.pttKey}<span class="error" role="alert">{errors.pttKey}</span>{/if}
    <p class="hint">
      Vale tecla ou botão lateral do mouse. O botão do mouse continua funcionando no jogo; já uma
      tecla fica só pro Jambo Talk enquanto você está num canal, então escolha uma que você não
      usa, como F8 ou uma do teclado numérico.
    </p>
  {/if}
</fieldset>

<style>
  .range {
    accent-color: var(--jambo);
  }
  .indent {
    padding-left: 42px;
  }
  .ends {
    display: flex;
    justify-content: space-between;
    margin-top: -4px;
    color: var(--muted);
    font-weight: 400;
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
    flex-shrink: 0;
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
</style>
