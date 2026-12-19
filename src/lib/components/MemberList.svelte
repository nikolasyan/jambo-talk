<script lang="ts">
  /**
   * Coluna da direita: quem está online e quem está offline. Recolhe pela
   * setinha do cabeçalho e vira uma faixa fina na borda, que abre de novo.
   */
  import { call } from "../stores/call.svelte";
  import { group } from "../stores/group.svelte";
  import { settings } from "../stores/settings.svelte";
  import { ui } from "../stores/ui.svelte";
  import { volumeMenu } from "../stores/volumeMenu.svelte";
  import Avatar from "./Avatar.svelte";
  import Cesta from "./Cesta.svelte";
  import Icon from "./Icon.svelte";
</script>

{#if !ui.membersOpen}
  <button
    class="rail"
    aria-label={`Mostrar a lista de membros (${group.online.length} online)`}
    title="Mostrar membros"
    onclick={() => ui.toggleMembers()}
  >
    <Icon name="users" size={20} />
    <span>{group.online.length}</span>
  </button>
{:else}
<aside aria-label="Membros">
  <div class="head">
    <p class="label">ONLINE — {group.online.length}</p>
    <button class="collapse" aria-label="Esconder a lista de membros" title="Esconder membros" onclick={() => ui.toggleMembers()}>
      <Icon name="chevrons-right" size={18} />
    </button>
  </div>
  <ul>
    {#each group.online as m (m.id)}
      <li oncontextmenu={(e) => volumeMenu.show(e, m.id, m.name, m.isMe)}>
        <Avatar id={m.id} name={m.name} avatar={m.avatar} size={32} online speaking={call.speaking[m.id]} />
        <div>
          <strong>{m.name}{m.isMe ? " (você)" : ""}</strong>
          <span>
            {#if m.screen}<em class="live">AO VIVO</em>{/if}
            {m.channel ? `em ${group.channelName(m.channel)}` : "Online"}
          </span>
        </div>
      </li>
    {/each}
  </ul>

  {#if group.offline.length}
    <p class="label later">OFFLINE — {group.offline.length}</p>
    <ul>
      {#each group.offline as m (m.id)}
        <li class="away">
          <Avatar id={m.id} name={m.name} avatar={m.avatar} size={32} />
          <div><strong>{m.name}</strong></div>
        </li>
      {/each}
    </ul>
  {/if}

  {#if settings.jambos && ui.basketOpen && call.channel}
    <div class="fruit"><Cesta /></div>
  {/if}
</aside>
{/if}

<style>
  aside {
    flex: 0 0 240px;
    display: flex;
    flex-direction: column;
    padding: 20px 16px;
    overflow-y: auto;
    background: var(--side);
    border-left: 1px solid var(--line);
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-top: -6px;
  }
  .head .label {
    padding-bottom: 0;
  }
  .collapse {
    display: flex;
    padding: 6px;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--faint);
  }
  .collapse:hover {
    background: var(--raised);
    color: var(--ink);
  }
  .head + ul {
    margin-top: 8px;
  }
  /* No pé da coluna, à vista mesmo com a lista comprida. */
  .fruit {
    position: sticky;
    bottom: -20px;
    margin-top: auto;
    padding: 16px 0;
    /* A cesta sobe de baixo daqui: cortar evita uma barra de rolagem relâmpago. */
    overflow: clip;
    background: linear-gradient(transparent, var(--side) 16px);
  }
  .fruit > :global(*) {
    animation: rise 0.35s cubic-bezier(0.2, 1.4, 0.5, 1);
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(60px);
    }
  }
  .rail {
    flex: 0 0 48px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 20px 0;
    border: 0;
    border-left: 1px solid var(--line);
    background: var(--side);
    color: var(--muted);
    font-size: 12px;
    font-weight: 700;
  }
  .rail:hover {
    color: var(--ink);
    background: var(--raised);
  }
  .label {
    margin: 0;
    padding: 0 8px 8px;
    color: var(--faint);
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.08em;
  }
  .later {
    padding-top: 20px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 6px 8px;
  }
  li div {
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  strong {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12px;
    color: var(--muted);
  }
  .away {
    color: var(--muted);
  }
  .live {
    white-space: nowrap;
    margin-right: 4px;
    padding: 0 5px;
    border-radius: 4px;
    background: var(--jambo);
    color: #fff;
    font-size: 10px;
    font-style: normal;
    font-weight: 800;
    letter-spacing: 0.06em;
  }
  .away :global(.avatar) {
    filter: saturate(0.3) brightness(0.7);
  }
</style>
