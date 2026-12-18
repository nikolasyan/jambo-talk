<script lang="ts">
  /**
   * Barra de canais: grupo, canais com quem está em cada um e seu painel.
   * Qualquer um cria, renomeia e apaga canais e renomeia o grupo; a mudança
   * chega pra todo mundo.
   */
  import { call } from "../stores/call.svelte";
  import { group } from "../stores/group.svelte";
  import { profile } from "../stores/profile.svelte";
  import { settings } from "../stores/settings.svelte";
  import { ui } from "../stores/ui.svelte";
  import { volumeMenu } from "../stores/volumeMenu.svelte";
  import { shortcutLabel } from "../keys";
  import Avatar from "./Avatar.svelte";
  import Brand from "./Brand.svelte";
  import Icon from "./Icon.svelte";
  import NameDialog from "./NameDialog.svelte";
  import PerfilDialog from "./PerfilDialog.svelte";

  let { selected, onselect }: { selected: string; onselect: (channel: string) => void } = $props();

  type Editing =
    | { kind: "create" }
    | { kind: "rename"; id: string; name: string }
    | { kind: "group" };
  let editing = $state<Editing | null>(null);
  let editingProfile = $state(false);

  const statusText = $derived.by(() => {
    if (group.net === "offline") {
      const secs = group.report?.retryInSecs;
      return secs ? `Sem conexão · tentando em ${secs}s` : "Sem conexão · tentando de novo";
    }
    return {
      starting: "Ligando a rede…",
      searching: "Procurando a galera…",
      connected: "Conectado",
    }[group.net];
  });
  const statusColor = $derived(
    {
      starting: "var(--faint)",
      searching: "var(--amber)",
      connected: "var(--leaf)",
      offline: "var(--pink)",
    }[group.net],
  );
  const myStatus = $derived(
    call.deafened
      ? "Áudio desligado"
      : call.muted
        ? "Microfone desligado"
        : call.channel && settings.voiceMode === "apertar"
          ? call.pttDown
            ? "Falando…"
            : `Segure ${shortcutLabel(settings.pttKey)} pra falar`
          : "Online",
  );

  function pick(id: string) {
    onselect(id);
    if (settings.joinOnClick) void call.join(id);
  }
</script>

<nav class="sidebar" aria-label="Canais">
  <header>
    <Brand />
    <button class="group-name" title="Renomear o grupo" onclick={() => (editing = { kind: "group" })}>
      <h1>{group.name}</h1>
      <span class="pencil"><Icon name="pencil" size={15} /></span>
    </button>
    <button class="status" title="Abrir o diagnóstico de conexão" onclick={() => ui.showDiagnostics()}>
      <span class="dot" style:background={statusColor}></span>
      {statusText} · {group.online.length} de {group.members.length} online
    </button>
  </header>

  <div class="channels">
    <div class="label-row">
      <p class="label">CANAIS DE VOZ</p>
      <button class="add" aria-label="Criar canal" title="Criar canal" onclick={() => (editing = { kind: "create" })}>
        <Icon name="plus" size={16} />
      </button>
    </div>
    {#each group.channels as channel (channel.id)}
      {@const inside = group.inChannel(channel.id)}
      <div class="channel-row">
        <button
          class="channel"
          class:active={channel.id === selected}
          aria-current={channel.id === selected}
          onclick={() => pick(channel.id)}
          ondblclick={() => call.join(channel.id)}
        >
          <Icon name="volume" size={18} />
          <span class="name">{channel.name}</span>
          {#if inside.length}<span class="count">{inside.length}</span>{/if}
        </button>
        <button
          class="edit"
          aria-label={`Editar o canal ${channel.name}`}
          title="Renomear ou apagar"
          onclick={() => (editing = { kind: "rename", id: channel.id, name: channel.name })}
        >
          <Icon name="pencil" size={14} />
        </button>
      </div>
      {#if inside.length}
        <ul class="inside">
          {#each inside as m (m.id)}
            <li oncontextmenu={(e) => volumeMenu.show(e, m.id, m.name, m.isMe)}>
              <Avatar id={m.id} name={m.name} avatar={m.avatar} size={24} speaking={call.speaking[m.id]} />
              <span class="member" class:is-me={m.isMe} title={m.name}>{m.name}</span>
              <span class="flags">
                {#if m.screen}<span class="live">AO VIVO</span>{/if}
                {#if m.cam}
                  <span class="flag" title="Câmera ligada"><Icon name="camera" size={15} /></span>
                {/if}
                {#if !m.mic}
                  <span class="muted" title="Microfone desligado"><Icon name="mic-off" size={15} /></span>
                {/if}
              </span>
            </li>
          {/each}
        </ul>
      {/if}
    {/each}
  </div>

  {#if call.channel}
    <div class="connected">
      <span class="dot" style:background="var(--leaf)"></span>
      <div>
        <strong>Voz conectada</strong>
        <span>{group.channelName(call.channel)} · {group.name}</span>
      </div>
    </div>
  {/if}

  <footer class="me">
    <button class="profile" title="Trocar nome e foto" onclick={() => (editingProfile = true)}>
      <Avatar id={profile.id} name={profile.name ?? ""} avatar={profile.avatar} size={36} online ground="var(--side-deep)" />
      <span class="who">
        <strong>{profile.name}</strong>
        <span>{myStatus}</span>
      </span>
    </button>
    <button
      class="toggle"
      class:off={call.muted}
      aria-label={call.muted ? "Ligar microfone" : "Desligar microfone"}
      aria-pressed={call.muted}
      onclick={() => call.toggleMute()}
    >
      <Icon name={call.muted ? "mic-off" : "mic"} />
    </button>
    <button
      class="toggle"
      class:off={call.deafened}
      aria-label={call.deafened ? "Ligar áudio" : "Desligar áudio"}
      aria-pressed={call.deafened}
      onclick={() => call.toggleDeafen()}
    >
      <Icon name={call.deafened ? "headphones-off" : "headphones"} />
    </button>
    <button class="toggle" aria-label="Ajustes" title="Ajustes" onclick={() => (settings.open = true)}>
      <Icon name="settings" />
    </button>
  </footer>
</nav>

{#if editingProfile}<PerfilDialog onclose={() => (editingProfile = false)} />{/if}

{#if editing?.kind === "create"}
  <NameDialog
    title="Criar canal de voz"
    label="Nome do canal"
    confirm="Criar"
    onsave={async (name) => {
      const id = await group.createChannel(name);
      onselect(id);
    }}
    onclose={() => (editing = null)}
  />
{:else if editing?.kind === "rename"}
  {@const id = editing.id}
  <NameDialog
    title="Editar canal"
    label="Nome do canal"
    initial={editing.name}
    confirm="Salvar"
    onsave={(name) => group.renameChannel(id, name)}
    ondelete={id === "geral" ? undefined : () => group.deleteChannel(id)}
    deleteLabel="Apagar canal"
    onclose={() => (editing = null)}
  />
{:else if editing?.kind === "group"}
  <NameDialog
    title="Renomear o grupo"
    label="Nome do grupo"
    initial={group.name}
    confirm="Salvar"
    onsave={(name) => group.rename(name)}
    onclose={() => (editing = null)}
  />
{/if}

<style>
  .sidebar {
    flex: 0 0 272px;
    display: flex;
    flex-direction: column;
    background: var(--side);
    border-right: 1px solid var(--line);
    min-height: 0;
  }
  header {
    padding: 20px 20px 16px;
    border-bottom: 1px solid var(--line);
  }
  .group-name {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    margin-top: 14px;
    padding: 0;
    border: 0;
    background: transparent;
    text-align: left;
  }
  h1 {
    margin: 0;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font: 700 20px/1.2 var(--font-title);
    letter-spacing: -0.02em;
  }
  .pencil,
  .edit {
    color: var(--faint);
    opacity: 0;
    transition: opacity 0.12s;
  }
  .group-name:hover .pencil,
  .group-name:focus-visible .pencil,
  .channel-row:hover .edit,
  .edit:focus-visible {
    opacity: 1;
  }
  .status {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 6px 0 0;
    padding: 2px 0;
    border: 0;
    background: transparent;
    color: var(--muted);
    font-size: 12px;
    text-align: left;
  }
  .status:hover {
    color: var(--ink-soft);
    text-decoration: underline;
  }
  .label-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .add {
    display: flex;
    padding: 4px;
    margin: 0 4px 8px 0;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--faint);
  }
  .add:hover {
    background: var(--raised);
    color: var(--ink);
  }
  .channel-row {
    position: relative;
    display: flex;
  }
  .channel-row .channel {
    flex: 1;
    min-width: 0;
  }
  .edit {
    position: absolute;
    right: 6px;
    top: 50%;
    transform: translateY(-50%);
    display: flex;
    padding: 6px;
    border: 0;
    border-radius: 6px;
    background: var(--raised);
  }
  .flags {
    flex-shrink: 0;
    margin-left: auto;
    margin-right: 8px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .live {
    white-space: nowrap;
    line-height: 1.5;
    padding: 0 6px;
    border-radius: 4px;
    background: var(--jambo);
    color: #fff;
    font-size: 10px;
    font-weight: 800;
    letter-spacing: 0.06em;
  }
  .flag {
    display: inline-flex;
    color: var(--muted);
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex-shrink: 0;
  }
  .channels {
    flex: 1;
    overflow-y: auto;
    padding: 16px 12px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .label {
    margin: 0;
    padding: 0 8px 8px;
    color: var(--faint);
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.08em;
  }
  .channel {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 44px;
    padding: 0 10px;
    border: 0;
    border-radius: 8px;
    background: transparent;
    color: var(--ink-soft);
    font-weight: 600;
    text-align: left;
  }
  .channel:hover {
    background: var(--raised);
  }
  .channel.active {
    background: var(--selected);
    color: var(--ink);
  }
  .channel .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .count {
    color: var(--muted);
    font-size: 12px;
  }
  .inside {
    list-style: none;
    margin: 0;
    padding: 4px 0 8px 38px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .inside li {
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 10px;
    height: 32px;
    color: var(--ink-soft);
  }
  /* O nome encolhe com reticências; os ícones à direita nunca quebram. */
  .member {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .member.is-me {
    color: var(--ink);
  }
  .muted {
    color: var(--pink-soft);
    display: inline-flex;
  }
  .connected {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 16px;
    border-top: 1px solid var(--line);
  }
  .connected strong {
    display: block;
    color: var(--leaf);
    font-size: 13px;
  }
  .connected span {
    font-size: 12px;
    color: var(--muted);
  }
  .me {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px;
    border-top: 1px solid var(--line);
    background: var(--side-deep);
  }
  .profile {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 10px;
    margin: -6px;
    padding: 6px;
    border: 0;
    border-radius: 8px;
    background: transparent;
    text-align: left;
  }
  .profile:hover {
    background: var(--raised);
  }
  .who {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .who strong {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .who span {
    font-size: 12px;
    color: var(--muted);
  }
  .toggle {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 44px;
    height: 44px;
    border: 0;
    border-radius: 8px;
    background: transparent;
    color: var(--ink-soft);
  }
  .toggle:hover {
    background: var(--raised);
  }
  .toggle.off {
    color: var(--pink-soft);
  }
</style>
