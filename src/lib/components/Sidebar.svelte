<script lang="ts">
  /** Barra de canais: grupo, canais com quem está em cada um e seu painel. */
  import { call } from "../stores/call.svelte";
  import { group } from "../stores/group.svelte";
  import { profile } from "../stores/profile.svelte";
  import Avatar from "./Avatar.svelte";
  import Brand from "./Brand.svelte";
  import Icon from "./Icon.svelte";

  let { selected, onselect }: { selected: string; onselect: (channel: string) => void } = $props();

  const statusText = $derived(
    {
      starting: "Ligando a rede…",
      searching: "Procurando a galera…",
      connected: "Conexão direta",
    }[group.net],
  );
  const statusColor = $derived(
    { starting: "var(--faint)", searching: "var(--amber)", connected: "var(--leaf)" }[group.net],
  );
  const myStatus = $derived(
    call.deafened ? "Áudio desligado" : call.muted ? "Microfone desligado" : "Online",
  );
</script>

<nav class="sidebar" aria-label="Canais">
  <header>
    <Brand />
    <h1>{group.name}</h1>
    <p class="status">
      <span class="dot" style:background={statusColor}></span>
      {statusText} · {group.online.length} de {group.members.length} online
    </p>
  </header>

  <div class="channels">
    <p class="label">CANAIS DE VOZ</p>
    {#each group.channels as channel (channel)}
      {@const inside = group.inChannel(channel)}
      <button
        class="channel"
        class:active={channel === selected}
        aria-current={channel === selected}
        onclick={() => onselect(channel)}
        ondblclick={() => call.join(channel)}
      >
        <Icon name="volume" size={18} />
        <span class="name">{channel}</span>
        {#if inside.length}<span class="count">{inside.length}</span>{/if}
      </button>
      {#if inside.length}
        <ul class="inside">
          {#each inside as m (m.id)}
            <li>
              <Avatar id={m.id} name={m.name} avatar={m.avatar} size={24} speaking={call.speaking[m.id]} />
              <span class:me={m.isMe}>{m.name}</span>
              {#if !m.mic}
                <span class="muted" title="Microfone desligado"><Icon name="mic-off" size={15} /></span>
              {/if}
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
        <span>{call.channel} · {group.name}</span>
      </div>
    </div>
  {/if}

  <footer class="me">
    <Avatar id={profile.id} name={profile.name ?? ""} avatar={profile.avatar} size={36} online ground="var(--side-deep)" />
    <div class="who">
      <strong>{profile.name}</strong>
      <span>{myStatus}</span>
    </div>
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
  </footer>
</nav>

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
  h1 {
    margin: 14px 0 0;
    font: 700 20px/1.2 var(--font-title);
    letter-spacing: -0.02em;
  }
  .status {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 6px 0 0;
    color: var(--muted);
    font-size: 12px;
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
    display: flex;
    align-items: center;
    gap: 10px;
    height: 32px;
    color: var(--ink-soft);
  }
  .inside .me {
    color: var(--ink);
  }
  .muted {
    margin-left: auto;
    margin-right: 8px;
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
