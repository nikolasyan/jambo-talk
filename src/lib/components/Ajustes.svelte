<script lang="ts">
  /**
   * Ajustes, separados por assunto. Áudio, vídeo e interface mudam uma cópia
   * e só valem no "Aplicar", que confirma o que deu certo e explica o que
   * falhou. Grupo e Sobre são ações na hora.
   */
  import { onMount } from "svelte";

  import { CAM_PRESETS, QUALITIES, SCREEN_PRESETS } from "../rtc/media";
  import { call, type SettingsErrors } from "../stores/call.svelte";
  import { settings, type Saved } from "../stores/settings.svelte";
  import AjustesAudio from "./AjustesAudio.svelte";
  import AjustesGrupo from "./AjustesGrupo.svelte";
  import AjustesSobre from "./AjustesSobre.svelte";
  import Dialog from "./Dialog.svelte";

  let { onclose }: { onclose: () => void } = $props();

  const TABS = [
    { id: "grupo", label: "Grupo" },
    { id: "audio", label: "Áudio" },
    { id: "video", label: "Vídeo" },
    { id: "interface", label: "Interface" },
    { id: "sobre", label: "Sobre" },
  ] as const;
  let tab = $state<(typeof TABS)[number]["id"]>("audio");

  // ——— Mudanças que esperam o Aplicar ———

  let draft = $state<Saved>(settings.snapshot());
  let applying = $state(false);
  let applied = $state(false);
  let errors = $state.raw<SettingsErrors>({});
  /** Tentou fechar com mudança sem aplicar. */
  let leaving = $state(false);

  const dirty = $derived.by(() => {
    const now = settings.snapshot();
    // O volume de cada pessoa não é daqui: muda no menu dela.
    return (Object.keys(now) as (keyof Saved)[]).some(
      (key) => key !== "volumes" && key !== "liveVolumes" && now[key] !== draft[key],
    );
  });
  const failures = $derived(Object.keys(errors).length);

  async function apply(): Promise<boolean> {
    applying = true;
    applied = false;
    leaving = false;
    try {
      errors = await call.applySettings($state.snapshot(draft));
      applied = true;
    } finally {
      applying = false;
    }
    return Object.keys(errors).length === 0;
  }

  function change() {
    applied = false;
    errors = {};
  }

  function tryClose() {
    if (dirty) leaving = true;
    else onclose();
  }

  onMount(() => {
    void settings.refresh();
  });

  /** O aparelho valendo agora, que pode não ser o escolhido: ele pode ter sido
   * desconectado. Vazio enquanto a escolha da tela ainda não foi aplicada. */
  function inUse(key: "micId" | "speakerId" | "camId"): string {
    if (draft[key] !== settings[key]) return "";
    if (key === "micId") return call.micOn ? call.micInUse : "";
    if (key === "speakerId" && settings.speakerMissing) return "a saída padrão do Windows, até a escolhida voltar";
    return "";
  }

  const label = (d: MediaDeviceInfo, i: number, what: string) => d.label || `${what} ${i + 1}`;
  /** "default" e "communications" são atalhos do Windows: já temos o padrão. */
  const real = (list: MediaDeviceInfo[]) =>
    list.filter((d) => d.deviceId !== "default" && d.deviceId !== "communications");
</script>

{#snippet device(title: string, key: "micId" | "speakerId" | "camId", list: MediaDeviceInfo[], what: string)}
  <label>
    <span>{title}</span>
    <select
      value={draft[key] ?? ""}
      onchange={(e) => {
        draft[key] = e.currentTarget.value || null;
        change();
      }}
    >
      <option value="">Padrão do Windows</option>
      {#each real(list) as d, i (d.deviceId)}
        <option value={d.deviceId}>{label(d, i, what)}</option>
      {/each}
      {#if draft[key] && list.every((d) => d.deviceId && d.deviceId !== draft[key])}
        <option value={draft[key]}>{what}: o aparelho escolhido não está conectado</option>
      {/if}
    </select>
    {#if inUse(key)}<span class="help">Usando agora: {inUse(key)}</span>{/if}
    {#if errors[key]}<span class="error" role="alert">{errors[key]}</span>{/if}
  </label>
{/snippet}

{#snippet toggle(
  key: "noiseSuppression" | "cutQuiet" | "channelSounds" | "touchSounds" | "videoOnClick" | "joinOnClick" | "animatedBackground" | "jambos" | "fancyLoader",
  title: string,
  text: string,
)}
  <label class="switch">
    <input type="checkbox" bind:checked={draft[key]} onchange={change} />
    <span>
      <strong>{title}</strong>
      <small>{text}</small>
      {#if errors[key]}<span class="error" role="alert">{errors[key]}</span>{/if}
    </span>
  </label>
{/snippet}

<Dialog title="Ajustes" width={700} height={620} onclose={tryClose}>
  <div class="ajustes">
    <div class="columns">
      <nav aria-label="Assuntos">
        {#each TABS as t (t.id)}
          <button class:active={tab === t.id} aria-current={tab === t.id} onclick={() => (tab = t.id)}>
            {t.label}
          </button>
        {/each}
      </nav>

      <div class="content">
        <!-- Sempre montada: ir em outro assunto não perde o código digitado. -->
        <div class="tab" hidden={tab !== "grupo"}><AjustesGrupo onclose={tryClose} /></div>
        {#if tab === "audio"}
          <AjustesAudio bind:draft {errors} {device} {toggle} onchange={change} />
        {:else if tab === "video"}
          {@render device("Câmera", "camId", settings.devices.cams, "Câmera")}
          <label>
            <span>Qualidade da câmera</span>
            <select bind:value={draft.camQuality} onchange={change}>
              {#each QUALITIES as q (q)}
                <option value={q}>{CAM_PRESETS[q].label} · {CAM_PRESETS[q].hint}</option>
              {/each}
            </select>
            {#if errors.camQuality}<span class="error" role="alert">{errors.camQuality}</span>{/if}
          </label>
          <label>
            <span>Qualidade da tela compartilhada</span>
            <select bind:value={draft.screenQuality} onchange={change}>
              {#each QUALITIES as q (q)}
                <option value={q}>{SCREEN_PRESETS[q].label} · {SCREEN_PRESETS[q].hint}</option>
              {/each}
            </select>
            {#if errors.screenQuality}<span class="error" role="alert">{errors.screenQuality}</span>{/if}
            <span class="help">
              O som vai junto. Pra mandar só a imagem, desligue a opção de áudio na janela em que você escolhe a tela.
            </span>
          </label>
          {@render toggle(
            "videoOnClick",
            "Ver tela e câmera só quando eu clicar",
            "O vídeo dos outros só chega depois do clique no quadro. Economiza internet e processador, seu e de quem compartilha. A voz não muda.",
          )}
        {:else if tab === "interface"}
          {@render toggle(
            "joinOnClick",
            "Entrar no canal com um clique",
            "Clicar no nome do canal já conecta, sem o botão do centro.",
          )}
          {@render toggle(
            "animatedBackground",
            "Fundo animado",
            "O fundo que se mexe e segue o mouse. Desligado, fica escuro e parado, mais leve.",
          )}
          {@render toggle(
            "jambos",
            "Cesta de jambos",
            "Num canal, clique no jambo do logo, no alto à esquerda, e arremesse jambos nos quadros. Todo mundo do canal vê. Desligada, você não joga nem vê os dos outros.",
          )}
          {@render toggle(
            "fancyLoader",
            "Animação de carregamento",
            "A Terra girando com um jambo em órbita enquanto conecta. Desligada, vira uma rodinha simples.",
          )}
        {:else if tab === "sobre"}
          <AjustesSobre onclose={tryClose} />
        {/if}

        {#if (tab === "audio" || tab === "video") && !settings.devices.mics.some((d) => d.label)}
          <p class="hint">Os nomes dos aparelhos aparecem depois que você testa o microfone ou entra num canal.</p>
        {/if}
      </div>
    </div>

    <footer>
      {#if leaving && dirty}
        <span class="result">Tem mudança sem aplicar.</span>
        <button class="ghost" onclick={onclose}>Descartar</button>
        <button
          class="apply"
          disabled={applying}
          onclick={async () => {
            if (await apply()) onclose();
          }}
        >
          Aplicar e fechar
        </button>
      {:else}
        <span class="result" class:bad={failures > 0} class:good={applied && failures === 0} role="status">
          {#if applying}
            Aplicando…
          {:else if applied && failures > 0}
            {failures === 1 ? "Uma mudança não foi aplicada" : `${failures} mudanças não foram aplicadas`}: o motivo está em vermelho.
          {:else if applied}
            Aplicado.{call.micInUse ? ` Microfone: ${call.micInUse}` : ""}
          {:else if dirty}
            Tem mudança sem aplicar.
          {/if}
        </span>
        <button class="apply" disabled={!dirty || applying} onclick={apply}>Aplicar</button>
      {/if}
    </footer>
  </div>
</Dialog>

<style>
  /* O que as abas têm em comum, pra não repetir em cada arquivo. O :where não
     pesa na conta: a regra de dentro da aba sempre ganha destas. */
  :global {
    :where(.ajustes) label {
      display: flex;
      flex-direction: column;
      gap: 8px;
      font-size: 13px;
      font-weight: 600;
      color: var(--ink-soft);
    }
    :where(.ajustes) .hint {
      margin: 0;
      font-size: 12px;
      color: var(--muted);
    }
    :where(.ajustes) .box {
      display: flex;
      flex-direction: column;
      gap: 8px;
      padding: 12px;
      border-radius: 10px;
      background: var(--raised);
    }
    :where(.ajustes) .code-row {
      display: flex;
      align-items: center;
      gap: 8px;
    }
    :where(.ajustes) .small {
      flex-shrink: 0;
      height: 32px;
      padding: 0 12px;
      border: 1px solid var(--line);
      border-radius: 8px;
      background: var(--side);
      font-size: 12px;
      font-weight: 700;
    }
    :where(.ajustes) .ghost {
      align-self: flex-start;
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
    :where(.ajustes) .small:disabled,
    :where(.ajustes) .ghost:disabled {
      opacity: 0.5;
    }
    :where(.ajustes) .help {
      color: var(--muted);
      font-size: 12px;
    }
    :where(.ajustes) .error {
      color: var(--pink-soft);
      font-size: 12px;
    }
    :where(.ajustes) .actions {
      display: flex;
      flex-wrap: wrap;
      gap: 12px;
    }
  }

  .ajustes {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .columns {
    flex: 1;
    min-height: 0;
    display: flex;
  }
  nav {
    flex: 0 0 148px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 16px 12px;
    border-right: 1px solid var(--line-soft);
  }
  nav button {
    height: 38px;
    padding: 0 12px;
    border: 0;
    border-radius: 8px;
    background: transparent;
    color: var(--muted);
    font-weight: 700;
    text-align: left;
  }
  nav button:hover {
    background: var(--raised);
  }
  nav .active {
    background: var(--selected);
    color: var(--ink);
  }
  .tab:not([hidden]) {
    display: contents;
  }
  .content {
    flex: 1;
    min-width: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 16px;
    padding: 20px 24px;
  }
  select {
    width: 100%;
    min-width: 0;
    height: 42px;
    /* À direita, espaço pra setinha, que é nossa: a do navegador cola na borda. */
    padding: 0 40px 0 12px;
    border-radius: 8px;
    border: 1px solid #3b2630;
    appearance: none;
    background: var(--bg)
      url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%23cdb8be' stroke-width='2.5' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='m6 9 6 6 6-6'/%3E%3C/svg%3E")
      no-repeat right 14px center / 16px;
    color: var(--ink);
    font: inherit;
    text-overflow: ellipsis;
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
    flex-shrink: 0;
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
    align-items: center;
    gap: 12px;
    min-height: 68px;
    padding: 12px 24px;
    border-top: 1px solid var(--line-soft);
  }
  .result {
    flex: 1;
    min-width: 0;
    color: var(--muted);
    font-size: 13px;
  }
  .result.good {
    color: var(--leaf);
  }
  .result.bad {
    color: var(--pink-soft);
  }
  .apply {
    flex-shrink: 0;
    height: 40px;
    padding: 0 22px;
    border: 0;
    border-radius: 99px;
    background: var(--jambo);
    color: #fff;
    font-weight: 700;
  }
  .apply:disabled {
    opacity: 0.45;
  }
</style>
