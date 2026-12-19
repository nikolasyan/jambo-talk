<script lang="ts">
  /**
   * Ajustes, separados por assunto. Áudio, vídeo e interface mudam uma cópia
   * e só valem no "Aplicar", que confirma o que deu certo e explica o que
   * falhou. Grupo e Sobre são ações na hora.
   */
  import { onMount } from "svelte";

  import { commands } from "../api";
  import { MIN_GROUP_CODE, newGroupCode } from "../groupCode";
  import { shortcutFrom, shortcutFromMouse, shortcutLabel } from "../keys";
  import { CAM_PRESETS, QUALITIES, SCREEN_PRESETS } from "../rtc/media";
  import { playTestSound } from "../rtc/speaker";
  import { call, type SettingsErrors } from "../stores/call.svelte";
  import { group } from "../stores/group.svelte";
  import { profile } from "../stores/profile.svelte";
  import { GATE_MAX, GATE_MIN, settings, type Saved } from "../stores/settings.svelte";
  import { ui } from "../stores/ui.svelte";
  import { updates } from "../stores/updates.svelte";
  import Icon from "./Icon.svelte";
  import MicTest from "./MicTest.svelte";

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

  // ——— Grupo ———

  // Código do grupo: escondido por padrão, porque quem tem ele entra no grupo.
  let showCode = $state(false);
  let codeCopied = $state(false);
  let groupAction = $state<"entrar" | "criar" | null>(null);
  let newCode = $state("");
  let codeError = $state<string | null>(null);
  let codeDone = $state<string | null>(null);

  async function copyCode() {
    await navigator.clipboard.writeText(profile.groupCode ?? "").catch(() => {});
    codeCopied = true;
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

  // ——— Tecla do apertar pra falar ———

  /** Esperando a pessoa apertar a tecla nova. */
  let recording = $state(false);

  function setKey(key: string) {
    recording = false;
    draft.pttKey = key;
    change();
  }

  /** Gravando: um botão lateral do mouse também vale. */
  function onMouse(e: MouseEvent) {
    if (!recording) return;
    const key = shortcutFromMouse(e);
    if (!key) return;
    e.preventDefault();
    setKey(key);
  }

  function onKey(e: KeyboardEvent) {
    if (!recording) {
      if (e.key === "Escape") tryClose();
      return;
    }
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
      soundError = "Não consegui tocar nessa saída. Ela ainda está conectada?";
    } finally {
      playing = false;
    }
  }

  onMount(() => {
    void settings.refresh();
  });

  const label = (d: MediaDeviceInfo, i: number, what: string) => d.label || `${what} ${i + 1}`;
  /** "default" e "communications" são atalhos do Windows: já temos o padrão. */
  const real = (list: MediaDeviceInfo[]) =>
    list.filter((d) => d.deviceId !== "default" && d.deviceId !== "communications");
</script>

<svelte:window onkeydown={onKey} onmousedown={onMouse} />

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
    </select>
    {#if errors[key]}<span class="error" role="alert">{errors[key]}</span>{/if}
  </label>
{/snippet}

{#snippet toggle(
  key: "noiseSuppression" | "cutQuiet" | "channelSounds" | "videoOnClick" | "joinOnClick" | "animatedBackground" | "jambos" | "fancyLoader",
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

<div class="backdrop" role="presentation" onclick={(e) => e.target === e.currentTarget && tryClose()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-label="Ajustes" tabindex="-1">
    <header>
      <h2>Ajustes</h2>
      <button class="close" aria-label="Fechar" onclick={tryClose}><Icon name="x" /></button>
    </header>

    <div class="columns">
      <nav aria-label="Assuntos">
        {#each TABS as t (t.id)}
          <button class:active={tab === t.id} aria-current={tab === t.id} onclick={() => (tab = t.id)}>
            {t.label}
          </button>
        {/each}
      </nav>

      <div class="content">
        {#if tab === "grupo"}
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
                  tryClose();
                }}
              >
                <Icon name="chevron-left" size={18} />
                Voltar pra tela inicial
              </button>
            </div>
          {/if}
        {:else if tab === "audio"}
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
                change();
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
                oninput={change}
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

          <fieldset>
            <legend>Modo de voz</legend>
            <label class="radio">
              <input type="radio" name="modo" value="aberto" bind:group={draft.voiceMode} onchange={change} />
              <span>
                <strong>Microfone aberto</strong>
                <small>Todo mundo ouve quando você fala.</small>
              </span>
            </label>
            <label class="radio">
              <input type="radio" name="modo" value="apertar" bind:group={draft.voiceMode} onchange={change} />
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
              Pra mandar o som junto, ligue a opção de compartilhar o áudio na janela em que você escolhe a tela.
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
        {:else}
          <div class="box">
            <strong>Versão {updates.current ?? "…"}</strong>
            <span class="help" role="status">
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
          <div class="actions">
            <button
              class="ghost"
              onclick={() => {
                ui.showDiagnostics();
                tryClose();
              }}
            >
              <Icon name="refresh" size={18} />
              Testar conexão
            </button>
            <button class="ghost" onclick={() => commands.logsOpen().catch((e) => console.warn(e))}>
              <Icon name="download" size={18} />
              Abrir pasta dos logs
            </button>
          </div>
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
    width: min(700px, calc(100% - 32px));
    height: min(620px, calc(100vh - 48px));
    display: flex;
    flex-direction: column;
    overflow: hidden;
    border-radius: 14px;
    background: var(--side);
    border: 1px solid var(--line);
  }
  header {
    display: flex;
    align-items: center;
    padding: 20px 24px 16px;
    border-bottom: 1px solid var(--line-soft);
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
  .content {
    flex: 1;
    min-width: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 16px;
    padding: 20px 24px;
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
  .hint {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
  .box {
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
  .small.main {
    border-color: var(--jambo);
    background: var(--jambo);
    color: #fff;
  }
  .small:disabled,
  .ghost:disabled {
    opacity: 0.5;
  }
  .help {
    color: var(--muted);
    font-size: 12px;
  }
  .done {
    color: var(--leaf);
    font-size: 12px;
  }
  .error {
    color: var(--pink-soft);
    font-size: 12px;
  }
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
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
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
  .ghost {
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
</style>
