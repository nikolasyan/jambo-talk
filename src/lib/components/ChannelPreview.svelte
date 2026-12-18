<script lang="ts">
  /**
   * Centro da tela antes de entrar no canal: mostra quem está lá e o botão de
   * entrar. Câmera e tela só aparecem depois de entrar.
   */
  import { joinNames } from "../names";
  import { call } from "../stores/call.svelte";
  import { group } from "../stores/group.svelte";
  import Avatar from "./Avatar.svelte";
  import Icon from "./Icon.svelte";
  import Noise from "./Noise.svelte";

  let { channel }: { channel: string } = $props();

  const inside = $derived(group.inChannel(channel));
  const name = $derived(group.channelName(channel));
  const title = $derived(
    inside.length === 0
      ? `Ninguém no ${name} ainda`
      : `${joinNames(inside.map((m) => m.name))} ${inside.length === 1 ? "está" : "estão"} no ${name}`,
  );
</script>

<div class="preview">
  <Noise />
  <div class="content">
    {#if inside.length}
      <div class="faces">
        {#each inside.slice(0, 6) as m (m.id)}
          <div class="face">
            <Avatar id={m.id} name={m.name} avatar={m.avatar} size={96} ground="var(--bg)" />
            <span>{m.name}</span>
          </div>
        {/each}
      </div>
    {/if}
    <h2>{title}</h2>
    <p>
      {inside.length
        ? "Entre no canal pra falar com eles. As câmeras e as telas compartilhadas só aparecem depois que você entra."
        : "Entre e fique esperando: quem abrir o app vai ver você aqui."}
    </p>
    {#if call.error}<p class="error" role="alert">{call.error}</p>{/if}
    <button class="primary" onclick={() => call.join(channel)} disabled={call.joining}>
      <Icon name="volume" size={18} />
      {call.joining ? "Entrando…" : call.channel ? "Trocar pra este canal" : "Entrar no canal"}
    </button>
  </div>
</div>

<style>
  .preview {
    position: relative;
    flex: 1;
    overflow: hidden;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 48px 24px;
    text-align: center;
  }
  .content {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 20px;
    max-width: 520px;
  }
  .faces {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 28px;
    margin-bottom: 8px;
  }
  .face {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
    font-weight: 600;
  }
  h2 {
    margin: 0;
    font: 700 30px/1.2 var(--font-title);
    letter-spacing: -0.02em;
  }
  p {
    margin: 0;
    max-width: 440px;
    color: var(--muted);
    font-size: 15px;
  }
  .error {
    color: var(--pink-soft);
  }
  .primary {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    height: 48px;
    padding: 0 28px;
    border: 0;
    border-radius: 99px;
    background: var(--jambo);
    color: #fff;
    font-weight: 700;
    font-size: 15px;
  }
  .primary:disabled {
    opacity: 0.6;
  }
</style>
