/**
 * Os cacos da Terra do carregamento, quando o meteoro bate (surpresa de quem
 * clica nela). O disco é cortado em fatias a partir do ponto da batida, e cada
 * fatia em duas: a parte de dentro e a da borda.
 */

export type Shard = {
  /** Recorte, em % do quadrado da Terra. */
  clip: string;
  /** Pra onde voa, em tamanhos da Terra. */
  x: number;
  y: number;
  /** Quanto tomba no caminho, em graus. */
  spin: number;
};

/** Onde o meteoro bate, em % (em cima à direita, de onde ele vem). */
export const IMPACT = { x: 60, y: 38 };

/** Ângulo de cada corte. Irregular de propósito, pra parecer quebrado. */
const CUTS = [8, 49, 101, 138, 187, 226, 279, 322];

/** Onde cada fatia se parte, do centro da batida até a borda. */
const BREAKS = [0.46, 0.6, 0.5, 0.64, 0.52, 0.6, 0.45, 0.55];

type Point = { x: number; y: number };

/** Da batida, nesse ângulo, até a borda do disco. */
function edge(degrees: number): Point {
  const a = (degrees * Math.PI) / 180;
  const [dx, dy] = [Math.cos(a), Math.sin(a)];
  const [ox, oy] = [IMPACT.x - 50, IMPACT.y - 50];
  const b = ox * dx + oy * dy;
  const reach = -b + Math.sqrt(b * b - (ox * ox + oy * oy - 50 * 50));
  return { x: IMPACT.x + dx * reach, y: IMPACT.y + dy * reach };
}

const between = (p: Point, part: number): Point => ({
  x: IMPACT.x + (p.x - IMPACT.x) * part,
  y: IMPACT.y + (p.y - IMPACT.y) * part,
});

function shard(points: Point[], push: number, spin: number): Shard {
  const middle = {
    x: points.reduce((sum, p) => sum + p.x, 0) / points.length - IMPACT.x,
    y: points.reduce((sum, p) => sum + p.y, 0) / points.length - IMPACT.y,
  };
  const far = Math.hypot(middle.x, middle.y) || 1;
  return {
    clip: `polygon(${points.map((p) => `${p.x.toFixed(1)}% ${p.y.toFixed(1)}%`).join(",")})`,
    x: (middle.x / far) * push,
    y: (middle.y / far) * push,
    spin,
  };
}

export const SHARDS: Shard[] = CUTS.flatMap((from, i) => {
  const next = (i + 1) % CUTS.length;
  const to = next === 0 ? CUTS[0] + 360 : CUTS[next];
  const [start, end] = [between(edge(from), BREAKS[i]), between(edge(to), BREAKS[next])];
  // A borda é curva: alguns pontos no meio, e o disco redondo apara a sobra.
  const rim = [0, 0.25, 0.5, 0.75, 1].map((t) => edge(from + (to - from) * t));
  const turn = i % 2 ? 1 : -1;
  return [
    shard([IMPACT, start, end], 0.55 + (i % 3) * 0.12, turn * (150 + i * 22)),
    shard([start, ...rim, end], 0.85 + (i % 4) * 0.13, turn * -(90 + i * 17)),
  ];
});
