<script lang="ts">
  /** Ícones de traço, no mesmo estilo das telas do design. */
  export type IconName =
    | "mic"
    | "mic-off"
    | "headphones"
    | "headphones-off"
    | "volume"
    | "volume-off"
    | "logout"
    | "camera"
    | "camera-off"
    | "image-plus"
    | "monitor"
    | "monitor-off"
    | "maximize"
    | "minimize"
    | "grid"
    | "eye"
    | "eye-off"
    | "chevron-left"
    | "chevron-up"
    | "chevron-down"
    | "chevrons-right"
    | "signal"
    | "check"
    | "x"
    | "alert"
    | "refresh"
    | "settings"
    | "download"
    | "plus"
    | "users"
    | "pencil";

  let { name, size = 20 }: { name: IconName; size?: number } = $props();

  const MIC =
    "M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z M19 10v2a7 7 0 0 1-14 0v-2 M12 19v3";
  const HEADPHONES =
    "M3 14h3a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a9 9 0 0 1 18 0v7a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3";
  const SLASH = " M2 2l20 20";
  const VIDEO =
    "m16 13 5.2 3.1a.5.5 0 0 0 .8-.4V8.3a.5.5 0 0 0-.8-.4L16 11 M4 6h10a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2Z";
  const MONITOR = "M4 3h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z M8 21h8 M12 17v4";

  const paths: Record<IconName, string> = {
    mic: MIC,
    "mic-off": MIC + SLASH,
    headphones: HEADPHONES,
    "headphones-off": HEADPHONES + SLASH,
    volume: "M11 5 6 9H2v6h4l5 4V5Z M15.5 8.5a5 5 0 0 1 0 7",
    "volume-off": "M11 5 6 9H2v6h4l5 4V5Z M22 9l-6 6 M16 9l6 6",
    logout: "M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4 M16 17l5-5-5-5 M21 12H9",
    camera: VIDEO,
    "camera-off": VIDEO + SLASH,
    // Foto de perfil: moldura de imagem com um "+" no canto.
    "image-plus":
      "M16 5h6 M19 2v6 M21 11.5V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h7.5 M21 15l-3.1-3.1a2 2 0 0 0-2.8 0L6 21 M7 9a2 2 0 1 0 4 0a2 2 0 1 0-4 0",
    monitor: MONITOR,
    "monitor-off": MONITOR + SLASH,
    maximize: "M15 3h6v6 M9 21H3v-6 M21 3l-7 7 M3 21l7-7",
    minimize: "M4 14h6v6 M20 10h-6V4 M14 10l7-7 M3 21l7-7",
    grid: "M4 3h6v7H4Z M14 3h6v7h-6Z M4 14h6v7H4Z M14 14h6v7h-6Z",
    eye: "M2 12a12 12 0 0 1 20 0 12 12 0 0 1-20 0Z M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z",
    "eye-off":
      "M10.7 5.1A10 10 0 0 1 22 12a13 13 0 0 1-1.7 2.7 M6.6 6.6A13 13 0 0 0 2 12a10 10 0 0 0 15.4 5.4 M9.9 9.9a3 3 0 1 0 4.2 4.2 M2 2l20 20",
    "chevron-left": "m15 18-6-6 6-6",
    "chevron-up": "m18 15-6-6-6 6",
    "chevron-down": "m6 9 6 6 6-6",
    "chevrons-right": "m6 17 5-5-5-5 M13 17l5-5-5-5",
    signal: "M4 20v-4 M9.5 20v-8 M15 20V8 M20.5 20V4",
    check: "M20 6 9 17l-5-5",
    x: "M18 6 6 18 M6 6l12 12",
    alert: "M12 9v4 M12 17h.01 M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0Z",
    refresh: "M21 12a9 9 0 0 1-15.5 6.2L3 16 M3 12a9 9 0 0 1 15.5-6.2L21 8 M21 3v5h-5 M3 21v-5h5",
    settings:
      "M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1Z",
    download: "M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4 M7 10l5 5 5-5 M12 15V3",
    plus: "M12 5v14 M5 12h14",
    users:
      "M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2 M9 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8Z M22 21v-2a4 4 0 0 0-3-3.9 M16 3.1a4 4 0 0 1 0 7.8",
    pencil: "M17 3a2.8 2.8 0 1 1 4 4L7.5 20.5 2 22l1.5-5.5Z M15 5l4 4",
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
