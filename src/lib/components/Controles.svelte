<script lang="ts">
  /** Botões do pé da chamada: microfone, áudio, câmera, tela, expandir e sair. */
  import { CAM_PRESETS, SCREEN_PRESETS } from "../rtc/media";
  import { micButton } from "../micButton";
  import { call } from "../stores/call.svelte";
  import { settings } from "../stores/settings.svelte";
  import { ui } from "../stores/ui.svelte";
  import Icon from "./Icon.svelte";
  import QualityMenu from "./QualityMenu.svelte";

  let { onexpand }: { onexpand: () => void } = $props();

  const mic = $derived(micButton());
</script>

<div class="controls" class:expanded={ui.expanded}>
  <button
    class="ctl"
    class:off={mic.off}
    aria-label={mic.label}
    title={mic.label}
    aria-pressed={mic.off}
    onclick={() => call.toggleMute()}
  >
    <Icon name={mic.off ? "mic-off" : "mic"} size={22} />
  </button>
  <button
    class="ctl"
    class:off={call.deafened}
    aria-label={call.deafened ? "Ligar áudio" : "Desligar áudio"}
    aria-pressed={call.deafened}
    onclick={() => call.toggleDeafen()}
  >
    <Icon name={call.deafened ? "headphones-off" : "headphones"} size={22} />
  </button>
  <div class="split" class:on={call.camOn}>
    <button
      class="ctl"
      class:on={call.camOn}
      aria-label={call.camOn ? "Desligar câmera" : "Ligar câmera"}
      aria-pressed={call.camOn}
      onclick={() => call.toggleCam()}
    >
      <Icon name={call.camOn ? "camera" : "camera-off"} size={22} />
    </button>
    <QualityMenu
      label="câmera"
      presets={CAM_PRESETS}
      value={settings.camQuality}
      inUse={call.camQualityInUse}
      onpick={(q) => call.setCamQuality(q)}
    />
  </div>
  <div class="split" class:on={call.screenOn}>
    <button
      class="ctl"
      class:on={call.screenOn}
      aria-label={call.screenOn ? "Parar de compartilhar a tela" : "Compartilhar a tela"}
      aria-pressed={call.screenOn}
      onclick={() => call.toggleScreen()}
    >
      <Icon name={call.screenOn ? "monitor-off" : "monitor"} size={22} />
    </button>
    <QualityMenu
      label="tela"
      presets={SCREEN_PRESETS}
      value={settings.screenQuality}
      onpick={(q) => call.setScreenQuality(q)}
    />
  </div>
  <button
    class="ctl"
    aria-label={ui.expanded ? "Sair do modo expandido" : "Modo expandido"}
    aria-pressed={ui.expanded}
    onclick={onexpand}
  >
    <Icon name={ui.expanded ? "minimize" : "maximize"} size={22} />
  </button>
  <button
    class="leave"
    onclick={() => {
      ui.collapse();
      void call.leave();
    }}
  >
    <Icon name="logout" />
    Sair
  </button>
</div>

<style>
  .controls {
    /* Por cima do fundo animado da chamada. */
    position: relative;
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 12px;
    padding: 16px 24px 28px;
  }
  .controls.expanded {
    padding: 8px 16px 16px;
  }
  .ctl {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 52px;
    height: 52px;
    border: 0;
    border-radius: 12px;
    background: var(--raised);
    color: var(--ink);
  }
  .ctl.off {
    background: var(--mute-bg);
    color: var(--pink-soft);
  }
  .ctl.on {
    background: #123524;
    color: var(--leaf);
  }
  /* Botão dividido: ligar/desligar à esquerda, qualidade à direita. */
  .split {
    display: flex;
    border-radius: 12px;
  }
  .split .ctl {
    border-radius: 12px 0 0 12px;
  }
  .split.on :global(.caret) {
    background: #123524;
    color: var(--leaf);
  }
  .leave {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 52px;
    padding: 0 20px;
    border: 0;
    border-radius: 12px;
    background: var(--jambo-deep);
    color: #fff;
    font-weight: 700;
  }
</style>
