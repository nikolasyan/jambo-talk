<script lang="ts">
  /** Ícones de traço, no mesmo estilo das telas do design. */
  export type IconName =
    | "mic"
    | "mic-off"
    | "headphones"
    | "headphones-off"
    | "volume"
    | "logout"
    | "camera"
    | "chevron-left";

  let { name, size = 20 }: { name: IconName; size?: number } = $props();

  const MIC =
    "M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z M19 10v2a7 7 0 0 1-14 0v-2 M12 19v3";
  const HEADPHONES =
    "M3 14h3a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a9 9 0 0 1 18 0v7a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3";
  const SLASH = " M2 2l20 20";

  const paths: Record<IconName, string> = {
    mic: MIC,
    "mic-off": MIC + SLASH,
    headphones: HEADPHONES,
    "headphones-off": HEADPHONES + SLASH,
    volume: "M11 5 6 9H2v6h4l5 4V5Z M15.5 8.5a5 5 0 0 1 0 7",
    logout: "M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4 M16 17l5-5-5-5 M21 12H9",
    camera:
      "m16 13 5.2 3.1a.5.5 0 0 0 .8-.4V8.3a.5.5 0 0 0-.8-.4L16 11 M4 6h10a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2Z",
    "chevron-left": "m15 18-6-6 6-6",
  };
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="2"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  <path d={paths[name]} />
</svg>
