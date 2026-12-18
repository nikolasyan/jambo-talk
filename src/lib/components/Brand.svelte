<script lang="ts">
  /** A fruta do Jambo com o nome e "TALK" embaixo ou do lado. */
  let { size = 24, stacked = false }: { size?: number; stacked?: boolean } = $props();
</script>

<div class="brand" class:stacked>
  <svg width={size} height={size} viewBox="0 0 32 32" fill="none" aria-hidden="true">
    <path
      d="M16 9.6c4.9 0 8.2 3.7 8.2 8.9 0 5.4-3.6 9.5-8.2 9.5s-8.2-4.1-8.2-9.5c0-5.2 3.3-8.9 8.2-8.9Z"
      fill="#FF5C7C"
    />
    <path d="M16 9.6V5.2" stroke="#FF5C7C" stroke-width="2.2" stroke-linecap="round" />
    <path
      d="M16.8 5.4c1.5-2.1 4.2-2.6 5.8-2.1.1 2.1-1.6 4.3-3.8 4.7-1.4.3-2.3-.3-2.4-1.1-.1-.6.1-1.1.4-1.5Z"
      fill="#4FD98E"
    />
  </svg>
  <div class="words">
    <span class="name" style:font-size="{Math.round(size * 0.66)}px">Jambo</span>
    <span class="talk">TALK</span>
  </div>
</div>

<style>
  .brand {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .words {
    display: flex;
    align-items: baseline;
    gap: 6px;
  }
  .stacked .words {
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
  }
  .name {
    font: 800 16px/1 var(--font-title);
    letter-spacing: -0.03em;
  }
  .talk {
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.16em;
    color: var(--faint);
  }
</style>
