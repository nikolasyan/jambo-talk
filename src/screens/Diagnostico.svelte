<script lang="ts">
  /**
   * Diagnóstico de conexão: testa, em ordem, cada peça que a chamada precisa
   * e diz o que falhou e o que fazer. Abre sozinho depois da tela de entrada
   * e pelo status na barra de canais.
   */
  import { onMount } from "svelte";

  import { alerts } from "../lib/alerts.svelte";
  import { commands } from "../lib/api";
  import Brand from "../lib/components/Brand.svelte";
  import ExportButton from "../lib/components/ExportButton.svelte";
  import Icon from "../lib/components/Icon.svelte";
  import Noise from "../lib/components/Noise.svelte";
  import { netSteps, type Step as NetStep } from "../lib/netText";
  import { checkMicrophone, checkStun, type FrontCheck } from "../lib/rtc/checks";
  import { group } from "../lib/stores/group.svelte";
  import { ui } from "../lib/stores/ui.svelte";

  type Action = { label: string; run: () => Promise<void> };
  type Step = NetStep & { action?: Action };

  const CLOCK: Action = { label: "Abrir Data e hora", run: () => commands.windowsSettingsOpen("relogio") };

  let stun = $state<FrontCheck | null>(null);
  let mic = $state<FrontCheck | null>(null);

  async function runFrontChecks() {
    stun = null;
    mic = null;
    [stun, mic] = await Promise.all([checkStun(group.iceServers), checkMicrophone()]);
  }

  async function again() {
    group.recheck().catch((e) => {
      console.warn("[diagnóstico] rede", e);
      alerts.show("net_test");
    });
    await runFrontChecks();
  }

  /** Toda ação daqui abre uma página das Configurações do Windows. */
  function runAction(action: Action) {
    action.run().catch((e) => {
      console.warn("[diagnóstico]", action.label, e);
      alerts.show("windows_settings");
    });
  }

  onMount(() => {
    void runFrontChecks();
  });

  const steps = $derived.by((): Step[] => {
    const net = netSteps(group).map((s): Step => (s.clock ? { ...s, action: CLOCK } : s));

    const stunStep: Step = !stun
      ? { title: "Voz (STUN)", state: "pending", detail: "Testando…" }
      : stun.ok
        ? { title: "Voz (STUN)", state: "ok", detail: stun.detail }
        : {
            title: "Voz (STUN)",
            state: "failed",
            detail: stun.detail,
            tip: "Redes muito fechadas, como o 4G de algumas operadoras ou Wi-Fi de empresa, podem barrar a voz direta.",
          };

    const micStep: Step = !mic
      ? { title: "Microfone", state: "pending", detail: "Testando…" }
      : mic.ok
        ? { title: "Microfone", state: "ok", detail: mic.detail }
        : {
            title: "Microfone",
            state: "failed",
            detail: mic.detail,
            action: mic.blocked
              ? {
                  label: "Abrir a privacidade do microfone",
                  run: () => commands.windowsSettingsOpen("microfone"),
                }
              : undefined,
          };

    return [...net, stunStep, micStep];
  });

  const failed = $derived(steps.filter((s) => s.state === "failed").length);
  const pending = $derived(steps.some((s) => s.state === "pending"));
  const summary = $derived(
    pending
      ? "Testando sua conexão…"
      : failed === 0
        ? "Tudo certo pra conversar"
        : failed === 1
          ? "Uma coisa precisa de atenção"
          : `${failed} coisas precisam de atenção`,
  );
</script>

<main class="screen">
  <Noise />
  <div class="scroll">
  <section class="card" aria-live="polite">
    <Brand size={32} />
    <div class="intro">
      <h1>{summary}</h1>
      <p>O app testa cada peça da chamada. Se algo falhar, ele diz o que fazer.</p>
    </div>

    <ol class="steps">
      {#each steps as step (step.title)}
        <li class={step.state}>
          <span class="mark" aria-hidden="true">
            {#if step.state === "ok"}
              <Icon name="check" size={16} />
            {:else if step.state === "failed"}
              <Icon name="x" size={16} />
            {:else if step.state === "waiting"}
              <span class="dots">…</span>
            {:else}
              <span class="spin"></span>
            {/if}
          </span>
          <div>
            <strong>{step.title}</strong>
            <span class="detail">{step.detail}</span>
            {#if step.tip}<span class="tip">{step.tip}</span>{/if}
            {#if step.action}
              {@const action = step.action}
              <button class="link" onclick={() => runAction(action)}>
                {action.label}
              </button>
            {/if}
          </div>
        </li>
      {/each}
    </ol>

    <div class="logs">
      <p>Se não conectar, exporte o diagnóstico e mande o arquivo pra quem cuida do app.</p>
      <ExportButton />
    </div>

    <div class="actions">
      <button class="ghost" onclick={again}>
        <Icon name="refresh" size={18} />
        Testar de novo
      </button>
      <button class="primary" onclick={() => ui.showChannels()}>Ir pros canais</button>
    </div>
  </section>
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
    padding: 40px 24px;
  }
  .card {
    margin: auto 0;
    position: relative;
    width: 100%;
    max-width: 560px;
    display: flex;
    flex-direction: column;
    gap: 22px;
    padding: 32px;
    background: var(--side);
    border: 1px solid var(--line-soft);
    border-radius: 16px;
  }
  .intro {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  h1 {
    margin: 0;
    font: 700 24px/1.2 var(--font-title);
    letter-spacing: -0.02em;
  }
  .intro p {
    margin: 0;
    color: var(--muted);
  }
  .steps {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .steps li {
    display: flex;
    gap: 14px;
    padding: 12px;
    border-radius: 10px;
  }
  .steps li.failed {
    background: #2a0f17;
  }
  .steps li div {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .mark {
    flex: 0 0 28px;
    height: 28px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    background: var(--raised);
    color: var(--muted);
  }
  .ok .mark {
    background: #123524;
    color: var(--leaf);
  }
  .failed .mark {
    background: var(--mute-bg);
    color: var(--pink-soft);
  }
  .waiting .mark {
    color: var(--amber);
  }
  .detail {
    color: var(--muted);
    font-size: 13px;
  }
  .tip {
    color: var(--pink-soft);
    font-size: 13px;
  }
  .spin {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    border: 2px solid var(--faint);
    border-top-color: transparent;
    animation: spin 0.9s linear infinite;
  }
  .dots {
    font-weight: 700;
    line-height: 1;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .logs {
    margin: 0;
    color: var(--muted);
    font-size: 13px;
  }
  li .link {
    align-self: flex-start;
    margin-top: 4px;
  }
  .link {
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--pink-soft);
    text-decoration: underline;
    font-size: inherit;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 12px;
  }
  .ghost,
  .primary {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 44px;
    padding: 0 20px;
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
</style>
