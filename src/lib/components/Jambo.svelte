<script lang="ts">
  /**
   * A fruta do Jambo: logo, carregamento, cesta e arremessos. O ícone do app
   * (`assets/app-icon.svg`) repete este desenho: mudou aqui, mude lá.
   */
  let { size = 40 }: { size?: number } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 32 32" fill="none" aria-hidden="true">
  <path d="M16 10.6V5.2" stroke="#9A5B33" stroke-width="2.2" stroke-linecap="round" />
  <path
    d="M16 9.6c4.9 0 8.2 3.7 8.2 8.9 0 5.4-3.6 9.5-8.2 9.5s-8.2-4.1-8.2-9.5c0-5.2 3.3-8.9 8.2-8.9Z"
    fill="#CE1F4D"
  />
  <!-- Sombra vinho do lado direito e embaixo. -->
  <path
    d="M20.48 10.87C22.81 12.37 24.2 15.12 24.2 18.5c0 5.4-3.6 9.5-8.2 9.5-1.84 0-3.52-.66-4.87-1.79.85.06 1.77.09 2.67.09 4.6 0 8.2-4.1 8.2-9.5 0-2.4-.5-4.4-1.52-5.93Z"
    fill="#A3122E"
  />
  <path d="M11.2 14.6c.9-1.6 2.2-2.4 3.6-2.6" stroke="#FFC2CC" stroke-width="1.6" stroke-linecap="round" />
  <path
    d="M16.8 5.4c1.5-2.1 4.2-2.6 5.8-2.1.1 2.1-1.6 4.3-3.8 4.7-1.4.3-2.3-.3-2.4-1.1-.1-.6.1-1.1.4-1.5Z"
    fill="#4FD98E"
  />
</svg>
