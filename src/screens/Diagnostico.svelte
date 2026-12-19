<script lang="ts">
  /**
   * Diagnóstico de conexão: testa, em ordem, cada peça que a chamada precisa
   * e diz o que falhou e o que fazer. Abre sozinho depois da tela de entrada
   * e pelo status na barra de canais.
   */
  import { onMount } from "svelte";

  import { commands } from "../lib/api";
  import Brand from "../lib/components/Brand.svelte";
  import Icon from "../lib/components/Icon.svelte";
  import Noise from "../lib/components/Noise.svelte";
  import { clockOffsetText, CLOCK_FIX } from "../lib/netText";
  import { checkMicrophone, checkStun, type FrontCheck } from "../lib/rtc/checks";
  import { group } from "../lib/stores/group.svelte";
  import { ui } from "../lib/stores/ui.svelte";

  type State = "pending" | "ok" | "failed" | "waiting";
  type Action = { label: string; run: () => Promise<void> };
  type Step = { title: string; state: State; detail: string; tip?: string; action?: Action };

  let stun = $state<FrontCheck | null>(null);
  let mic = $state<FrontCheck | null>(null);

  async function runFrontChecks() {
    stun = null;
    mic = null;
    [stun, mic] = await Promise.all([checkStun(group.iceServers), checkMicrophone()]);
  }

  async function again() {
    void group.recheck().catch(() => {});
    await runFrontChecks();
  }

  onMount(() => {
    void runFrontChecks();
  });

  const steps = $derived.by((): Step[] => {
    const r = group.report;
    const relay = r?.relay ?? "pending";
    const dht = r?.dht ?? "pending";

    const internet: Step = !group.internet
      ? {
          title: "Internet",
          state: "failed",
          detail: "O Windows diz que este PC está sem internet.",
          tip: "Confira o Wi-Fi ou o cabo e teste de novo.",
        }
      : relay === "ok" || dht === "ok"
        ? { title: "Internet", state: "ok", detail: "Este PC chega na internet." }
        : relay === "failed" && dht === "failed"
          ? {
              title: "Internet",
              state: "failed",
              detail: "Nenhum serviço de fora respondeu.",
              tip: "Pode ser a internet, um antivírus ou um proxy bloqueando o app.",
            }
          : { title: "Internet", state: "pending", detail: "Testando…" };

    const offset = r?.clockOffsetSecs ?? null;
    const clockStep: Step =
      offset === null
        ? {
            title: "Relógio do Windows",
            state: "waiting",
            detail: "Conferindo a hora. Se ela estiver errada, o app não acha a galera.",
          }
        : r?.clock === "failed"
          ? {
              title: "Relógio do Windows",
              state: "failed",
              detail: `Está ${clockOffsetText(offset)}. Com a hora errada, o app não acha a galera.`,
              tip: CLOCK_FIX,
              action: {
                label: "Abrir Data e hora",
                run: () => commands.windowsSettingsOpen("relogio"),
              },
            }
          : { title: "Relógio do Windows", state: "ok", detail: "A hora está certa." };

    const relayStep: Step =
      relay === "ok"
        ? {
            title: "Servidor de reserva",
            state: "ok",
            detail: "Conectado. Se a conexão direta não rolar, a conversa passa por ele.",
          }
        : relay === "failed"
          ? {
              title: "Servidor de reserva",
              state: "failed",
              detail: "O servidor de reserva do iroh não respondeu.",
              tip: "Algum firewall ou antivírus pode estar barrando o Jambo Talk. Libere o app e teste de novo.",
            }
          : { title: "Servidor de reserva", state: "pending", detail: "Testando…" };

    const dhtStep: Step =
      dht === "ok"
        ? {
            title: "Lista telefônica (DHT)",
            state: "ok",
            detail: `A DHT respondeu: ${r?.dhtNodes ?? 0} nós encontrados.`,
          }
        : dht === "failed"
          ? {
              title: "Lista telefônica (DHT)",
              state: "failed",
              detail: "A DHT do BitTorrent não respondeu nesta rede, então o app não acha o grupo por ela.",
              tip: "Libere o Jambo Talk no Firewall do Windows pra redes privadas e públicas. Se continuar, o roteador ou o provedor deve estar barrando o tráfego UDP: teste em outra rede, tipo o 4G do celular.",
            }
          : { title: "Lista telefônica (DHT)", state: "pending", detail: "Procurando nós da DHT…" };

    const neighbors = r?.neighbors ?? 0;
    const groupStep: Step =
      neighbors > 0
        ? {
            title: "Grupo",
            state: "ok",
            detail: `Conectado a ${neighbors === 1 ? "1 amigo" : `${neighbors} amigos`}.`,
          }
        : group.net === "offline"
          ? {
              title: "Grupo",
              state: "failed",
              detail: r?.retryInSecs
                ? `A conexão com o grupo caiu. Tentando de novo em ${r.retryInSecs}s.`
                : "A conexão com o grupo caiu. Tentando de novo…",
              tip: r?.lastError ?? undefined,
            }
          : {
              title: "Grupo",
              state: "waiting",
              detail:
                "Procurando a galera. Se ninguém mais estiver com o app aberto, é normal ficar aqui: não é erro.",
            };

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

    return [internet, clockStep, relayStep, dhtStep, groupStep, stunStep, micStep];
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
              <button class="link" onclick={() => action.run().catch((e) => console.warn(e))}>
                {action.label}
              </button>
            {/if}
          </div>
        </li>
      {/each}
    </ol>

    <p class="logs">
      Se não conectar, abra a
      <button class="link" onclick={() => commands.logsOpen().catch((e) => console.warn(e))}>
        pasta dos logs
      </button>
      e mande o arquivo de hoje pra quem cuida do app.
    </p>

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
