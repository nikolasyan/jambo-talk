/**
 * Arremesso de jambos: sai da cesta, voa pra onde o movimento apontou e
 * estoura no quadro de alguém ou, se errar, some no fundo.
 *
 * Quem mira e decide se acertou é o PC de quem arremessou. Os outros só
 * recebem o acerto (em quem e em que ponto do quadro) e mostram o mesmo
 * jambo voando; um erro ninguém mais vê.
 */
import { settings } from "./settings.svelte";

export type Point = { x: number; y: number };

/** Um acerto, como vai pra quem está no canal. */
export type Hit = {
  /** Id de quem levou. */
  at: string;
  kind: "cam" | "screen";
  /** Ponto do quadro, de 0 a 1. */
  x: number;
  y: number;
};

export type Flight = {
  id: number;
  from: Point;
  /** Velocidade ao sair da mão, em px/ms. */
  speed: Point;
  /** Quanto leva até a altura dos quadros. */
  ms: number;
  /** Veio de outra pessoa: o alvo já está decidido. */
  hit: Hit | null;
};

/** Jambo que errou: passou da altura dos quadros e segue caindo, por trás deles. */
export type Lost = { id: number; at: Point; speed: Point; spin: number };

export type Splat = Hit & { id: number };

type Sample = Point & { t: number };

/** Só o finalzinho do movimento conta como embalo. */
const SWING_MS = 90;
/** Quanto do embalo da mão vira velocidade, e o teto dela em px/ms. */
const POWER = 0.62;
const MAX_SPEED = 1.9;
/** Puxa pra baixo o tempo todo, em px/ms². */
export const GRAVITY = 0.0018;
/** Giro completo do jambo até chegar nos quadros, em graus. */
export const SPIN = 540;
/** Tempo de voo: curto pra quem só solta em cima, cheio pra quem arremessa. */
const DROP_MS = 180;
const THROW_MS = 700;
/** Quanto dura a queda no fundo. */
export const VOID_MS = 2400;
/** Intervalo mínimo entre dois arremessos. */
const COOLDOWN_MS = 200;
const SPLAT_MS = 5000;
const MAX_PER_TILE = 8;
/** De uma pessoa só, no máximo tantos jambos nesse tempo. */
const FLOOD = { count: 10, ms: 4000 };

class JambosStore {
  /** Jambo na mão, seguindo o mouse. */
  held = $state.raw<Point | null>(null);
  flights = $state.raw<Flight[]>([]);
  lost = $state.raw<Lost[]>([]);
  splats = $state.raw<Splat[]>([]);

  /** Conta o acerto pra quem está no canal. Quem liga é a chamada. */
  onHit: (hit: Hit) => void = () => {};

  private samples: Sample[] = [];
  private lastThrow = 0;
  private nextId = 1;
  private received = new Map<string, number[]>();

  grab(at: Point): void {
    this.samples = [{ ...at, t: performance.now() }];
    this.held = at;
  }

  move(at: Point): void {
    if (!this.held) return;
    const t = performance.now();
    this.samples = [...this.samples.filter((s) => t - s.t < SWING_MS), { ...at, t }];
    this.held = at;
  }

  /** Solta. Parado em cima da cesta, o jambo só volta pra ela. */
  release(at: Point, overBasket: boolean): void {
    if (!this.held) return;
    this.move(at);
    this.held = null;
    const now = performance.now();
    const first = this.samples[0];
    const span = Math.max(now - first.t, 24);
    const swing = { x: (at.x - first.x) / span, y: (at.y - first.y) / span };
    const speed = Math.hypot(swing.x, swing.y);
    if (overBasket && speed < 0.3) return;
    if (now - this.lastThrow < COOLDOWN_MS) return;
    this.lastThrow = now;

    const power = speed ? Math.min(speed * POWER, MAX_SPEED) / speed : 0;
    const ms = DROP_MS + (THROW_MS - DROP_MS) * Math.min(speed, 1);
    this.launch({ from: at, speed: { x: swing.x * power, y: swing.y * power }, ms, hit: null });
  }

  cancel(): void {
    this.held = null;
  }

  /** O voo acabou: estoura no quadro que estiver ali ou segue pro fundo. */
  land(flight: Flight): void {
    if (!this.flights.includes(flight)) return;
    this.flights = this.flights.filter((f) => f !== flight);
    if (flight.hit) {
      this.splash(flight.hit);
      return;
    }
    const to = position(flight, flight.ms);
    const tile = document.elementFromPoint(to.x, to.y)?.closest<HTMLElement>("[data-tile]");
    if (tile) {
      const box = tile.getBoundingClientRect();
      const [at, kind] = (tile.dataset.tile ?? "").split(":");
      const hit: Hit = {
        at,
        kind: kind === "screen" ? "screen" : "cam",
        x: (to.x - box.left) / box.width,
        y: (to.y - box.top) / box.height,
      };
      this.splash(hit);
      this.onHit(hit);
      return;
    }
    // Não para no ar: chega no fundo com a velocidade que tinha.
    const { speed, ms } = flight;
    const lost: Lost = {
      id: this.nextId++,
      at: to,
      speed: { x: speed.x, y: speed.y + GRAVITY * ms },
      spin: turn(speed) * (SPIN / ms),
    };
    this.lost = [...this.lost.slice(-11), lost];
    window.setTimeout(() => (this.lost = this.lost.filter((l) => l !== lost)), VOID_MS);
  }

  /** Alguém do canal acertou alguém: mostra o mesmo jambo aqui. */
  receive(from: string, hit: Hit): void {
    if (!settings.jambos || document.hidden || !valid(hit) || this.flooding(from)) return;
    const tile = find(hit.at, hit.kind);
    if (!tile) return;
    const here: Hit = { at: hit.at, kind: hit.kind, x: hit.x, y: hit.y };
    if (tile.dataset.tile !== `${hit.at}:${hit.kind}`) here.kind = hit.kind === "cam" ? "screen" : "cam";
    const box = tile.getBoundingClientRect();
    const to = { x: box.left + box.width * hit.x, y: box.top + box.height * hit.y };
    if (!inside(to, stage())) {
      this.splash(here); // Quadro fora da vista: sem voo.
      return;
    }
    const thrower = (find(from, "cam") ?? null)?.getBoundingClientRect();
    const start =
      thrower && from !== hit.at
        ? { x: thrower.left + thrower.width / 2, y: thrower.top + thrower.height / 2 }
        : { x: window.innerWidth + 30, y: window.innerHeight * 0.8 };
    // O alvo já está decidido: acha o lançamento que chega nele.
    const [dx, dy] = [to.x - start.x, to.y - start.y];
    const ms = Math.min(420 + Math.hypot(dx, dy) * 0.35, THROW_MS + 100);
    const speed = { x: dx / ms, y: dy / ms - (GRAVITY * ms) / 2 };
    this.launch({ from: start, speed, ms, hit: here });
  }

  clear(): void {
    this.held = null;
    this.flights = [];
    this.lost = [];
    this.splats = [];
    this.received.clear();
  }

  private launch(flight: Omit<Flight, "id">): void {
    this.flights = [...this.flights.slice(-23), { ...flight, id: this.nextId++ }];
  }

  private splash(hit: Hit): void {
    const splat = { ...hit, id: this.nextId++ };
    const same = this.splats.filter((s) => s.at === hit.at && s.kind === hit.kind);
    const oldest = same.length >= MAX_PER_TILE ? same[0] : null;
    this.splats = [...this.splats.filter((s) => s !== oldest), splat];
    window.setTimeout(() => (this.splats = this.splats.filter((s) => s !== splat)), SPLAT_MS);
    find(hit.at, hit.kind)?.animate(
      [0, -5, 4, -2, 0].map((x) => ({ transform: `translateX(${x}px)` })),
      { duration: 260 },
    );
  }

  private flooding(from: string): boolean {
    const now = performance.now();
    const recent = (this.received.get(from) ?? []).filter((t) => now - t < FLOOD.ms);
    if (recent.length < FLOOD.count) recent.push(now);
    else return true;
    this.received.set(from, recent);
    return false;
  }
}

/** Onde o jambo está depois de `t` ms no ar. */
export function position({ from, speed }: Pick<Flight, "from" | "speed">, t: number): Point {
  return { x: from.x + speed.x * t, y: from.y + speed.y * t + (GRAVITY * t * t) / 2 };
}

/** Gira pro lado em que vai. */
export function turn(speed: Point): 1 | -1 {
  return speed.x < 0 ? -1 : 1;
}

function valid(hit: Hit): boolean {
  const part = (n: unknown) => typeof n === "number" && n >= 0 && n <= 1;
  return typeof hit?.at === "string" && (hit.kind === "cam" || hit.kind === "screen") && part(hit.x) && part(hit.y);
}

/** O quadro da pessoa na tela. Se o pedido estiver escondido, vale o outro. */
function find(id: string, kind: "cam" | "screen"): HTMLElement | null {
  const get = (k: string) => document.querySelector<HTMLElement>(`[data-tile="${CSS.escape(`${id}:${k}`)}"]`);
  return get(kind) ?? get(kind === "cam" ? "screen" : "cam");
}

/** Área da chamada, onde fica o fundo. */
function stage(): DOMRect | null {
  return document.querySelector(".call")?.getBoundingClientRect() ?? null;
}

function inside(p: Point, box: DOMRect | null): boolean {
  return !!box && p.x >= box.left && p.x <= box.right && p.y >= box.top && p.y <= box.bottom;
}

export const jambos = new JambosStore();
