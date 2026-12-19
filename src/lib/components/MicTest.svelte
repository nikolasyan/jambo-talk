<script lang="ts">
  /**
   * Teste do microfone em Ajustes: uma barra que se mexe com a voz, já com o
   * aparelho e o tratamento escolhidos, antes mesmo de aplicar. Com o corte
   * de sons baixos ligado, mostra onde ele corta.
   */
  import { onDestroy, untrack } from "svelte";

  import { MicPipeline } from "../rtc/audio";
  import { micErrorText } from "../rtc/checks";

  let {
    micId,
    suppress,
    gate,
  }: { micId: string | null; suppress: boolean; gate: number | null } = $props();

  /** A barra vai deste nível (dB) até 0. */
  const FLOOR = -80;
  const percent = (db: number) => Math.max(0, Math.min(100, ((db - FLOOR) / -FLOOR) * 100));

  let pipeline: MicPipeline | null = null;
  let running = $state(false);
  let level = $state(FLOOR);
  let label = $state("");
  let error = $state<string | null>(null);
  let timer: number | null = null;
  /** Muda a cada abertura: uma que termina atrasada não vale mais. */
  let turn = 0;

  async function start() {
    stop();
    const mine = ++turn;
    running = true;
    error = null;
    try {
      const opened = await MicPipeline.open(micId, { suppress, gate, volume: 1 });
      if (mine !== turn) return opened.close();
      pipeline = opened;
      label = opened.label;
      timer = window.setInterval(() => {
        // Desce devagar, pra dar tempo de ler o pico.
        level = Math.max(opened.level(), level - 4);
      }, 50);
    } catch (e) {
      if (mine !== turn) return;
      console.warn("[ajustes] teste do microfone", e);
      error = micErrorText(e);
      running = false;
    }
  }

  function stop() {
    turn += 1;
    if (timer !== null) window.clearInterval(timer);
    timer = null;
    pipeline?.close();
    pipeline = null;
    running = false;
    level = FLOOR;
    label = "";
  }

  // Trocou o microfone escolhido no meio do teste: testa o novo.
  $effect(() => {
    void micId;
    untrack(() => {
      error = null;
      if (running) void start();
    });
  });
  $effect(() => {
    const on = suppress;
    const at = gate;
    untrack(() => {
      void pipeline?.setSuppression(on);
      void pipeline?.setGate(at);
    });
  });

  onDestroy(stop);
</script>

<div class="test">
  <div class="line">
    <button type="button" onclick={() => (running ? stop() : start())}>
      {running ? "Parar teste" : "Testar microfone"}
    </button>
    <div
      class="bar"
      role="meter"
      aria-label="Nível do microfone"
      aria-valuemin="0"
      aria-valuemax="100"
      aria-valuenow={Math.round(percent(level))}
    >
      <span
        class="fill"
        class:cut={gate !== null && level < gate}
        style:width={`${running ? percent(level) : 0}%`}
      ></span>
      {#if gate !== null}<span class="mark" style:left={`${percent(gate)}%`}></span>{/if}
    </div>
  </div>
  {#if error}
    <span class="error" role="alert">{error}</span>
  {:else if label}
    <span class="help">
      Testando: {label}.
      {gate === null
        ? "Fale alguma coisa: a barra tem que se mexer."
        : "Só passa o que chega depois do risco: a sua voz deve passar dele, os barulhos não."}
    </span>
  {/if}
</div>

<style>
  .test {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .line {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  button {
    flex-shrink: 0;
    height: 36px;
    padding: 0 14px;
    border: 1px solid var(--line);
    border-radius: 99px;
    background: transparent;
    font-size: 13px;
    font-weight: 700;
  }
  .bar {
    position: relative;
    flex: 1;
    height: 12px;
    border-radius: 99px;
    background: var(--bg);
    border: 1px solid var(--line);
  }
  .fill {
    display: block;
    height: 100%;
    border-radius: 99px;
    background: var(--leaf);
    transition: width 60ms linear;
  }
  .fill.cut {
    background: var(--faint);
  }
  .mark {
    position: absolute;
    top: -4px;
    bottom: -4px;
    width: 2px;
    margin-left: -1px;
    background: var(--pink);
  }
  .help {
    color: var(--muted);
    font-size: 12px;
  }
  .error {
    color: var(--pink-soft);
    font-size: 12px;
  }
</style>
