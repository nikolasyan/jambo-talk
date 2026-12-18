<script lang="ts">
  /** Coluna da direita: quem está online e quem está offline. */
  import { call } from "../stores/call.svelte";
  import { group } from "../stores/group.svelte";
  import Avatar from "./Avatar.svelte";
</script>

<aside aria-label="Membros">
  <p class="label">ONLINE — {group.online.length}</p>
  <ul>
    {#each group.online as m (m.id)}
      <li>
        <Avatar id={m.id} name={m.name} avatar={m.avatar} size={32} online speaking={call.speaking[m.id]} />
        <div>
          <strong>{m.name}{m.isMe ? " (você)" : ""}</strong>
          <span>{m.channel ? `em ${m.channel}` : "sem canal"}</span>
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
</aside>

<style>
  aside {
    flex: 0 0 240px;
    padding: 20px 16px;
    overflow-y: auto;
    background: var(--side);
    border-left: 1px solid var(--line);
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
    font-size: 12px;
    color: var(--muted);
  }
  .away {
    color: var(--muted);
  }
  .away :global(.avatar) {
    filter: saturate(0.3) brightness(0.7);
  }
</style>
