<script lang="ts">
  /** Centro da tela dentro do canal: um quadro por pessoa e os controles. */
  import { call } from "../stores/call.svelte";
  import { group } from "../stores/group.svelte";
  import Avatar from "./Avatar.svelte";
  import Icon from "./Icon.svelte";

  let { channel }: { channel: string } = $props();

  const inside = $derived(group.inChannel(channel));
</script>

<div class="call">
  <div class="tiles">
    {#each inside as m (m.id)}
      <div class="tile" class:speaking={call.speaking[m.id]}>
        <Avatar id={m.id} name={m.name} avatar={m.avatar} size={88} ground="var(--tile)" />
        <span class="tag">
          {m.isMe ? "Você" : m.name}
          {#if !m.mic}<Icon name="mic-off" size={14} />{/if}
        </span>
      </div>
    {/each}
  </div>

  {#if inside.length === 1}
    <p class="alone">Só você por aqui. Quem entrar no {channel} vai aparecer aqui na hora.</p>
  {/if}

  <div class="controls">
    <button
      class="ctl"
      class:off={call.muted}
      aria-label={call.muted ? "Ligar microfone" : "Desligar microfone"}
      aria-pressed={call.muted}
      onclick={() => call.toggleMute()}
    >
      <Icon name={call.muted ? "mic-off" : "mic"} size={22} />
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
    <button class="leave" onclick={() => call.leave()}>
      <Icon name="logout" />
      Sair
    </button>
  </div>
</div>

<style>
  .call {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .tiles {
    flex: 1;
    display: flex;
    flex-wrap: wrap;
    align-content: center;
    justify-content: center;
    gap: 16px;
    padding: 24px;
    overflow-y: auto;
  }
  .tile {
    position: relative;
    flex: 1 1 300px;
    max-width: 360px;
    aspect-ratio: 16 / 10;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: 14px;
    background: var(--tile);
    border: 2px solid var(--tile);
    transition: border-color 0.12s;
  }
  .tile.speaking {
    border-color: var(--leaf);
  }
  .tag {
    position: absolute;
    left: 12px;
    bottom: 12px;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 10px;
    border-radius: 6px;
    background: var(--bg);
    font-size: 13px;
    font-weight: 600;
    color: var(--ink);
  }
  .tag :global(svg) {
    color: var(--pink-soft);
  }
  .alone {
    margin: 0 0 8px;
    text-align: center;
    color: var(--muted);
  }
  .controls {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 12px;
    padding: 16px 24px 32px;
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
