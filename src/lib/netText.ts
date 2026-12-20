/**
 * O que está errado na conexão, com o motivo e o que fazer. Uma regra só pra
 * cada problema, mostrada de dois jeitos: o diagnóstico lista todas as etapas
 * (`netSteps`) e o aviso escolhe a que mais explica o resto (`netNotice`).
 */
import type { CheckState, NetReport, NetStatus } from "./api";

/** A parte do grupo que fala da conexão (`stores/group.svelte.ts`). */
export type NetView = {
  report: NetReport | null;
  /** O Windows diz que tem internet. */
  internet: boolean;
  net: NetStatus;
  /** Faz tempo que procura e ainda não achou ninguém. */
  searchingLong: boolean;
};

export type Step = {
  title: string;
  /** `waiting`: ainda não deu pra saber, e tudo bem. */
  state: CheckState | "waiting";
  detail: string;
  tip?: string;
  /** Resolve em Data e hora do Windows. */
  clock?: boolean;
};

type Result = Omit<Step, "title">;

export type Notice = {
  id: string;
  title: string;
  text: string;
  /** Botões, em ordem. O primeiro fica em destaque. */
  actions: ("clock" | "retry" | "details")[];
  calm?: boolean;
};

const NO_INTERNET = "Confira o Wi-Fi ou o cabo. Quando a internet voltar, o app reconecta sozinho.";
const BLOCKED = "Pode ser a internet, um antivírus ou um firewall bloqueando o Jambo Talk.";
const CLOCK_WHY = "Com a hora errada, o app não acha a galera.";
const CLOCK_FIX =
  'Em Data e hora do Windows, ligue "Definir horário automaticamente" e clique em "Sincronizar agora".';
const FIREWALL = "Libere o Jambo Talk no Firewall do Windows, em redes privadas e públicas.";

/** As regras. */
function read({ report, internet, net }: NetView) {
  const relay = report?.relay ?? "pending";
  const dht = report?.dht ?? "pending";
  const neighbors = report?.neighbors ?? 0;
  const offset = report?.clockOffsetSecs ?? null;
  const secs = report?.retryInSecs;
  return {
    relay,
    dht,
    neighbors,
    offline: !internet,
    /** Nem o servidor de reserva nem a DHT: nada de fora responde. */
    blocked: relay === "failed" && dht === "failed",
    /** Quanto o relógio está errado, ou `null` se está certo ou não se sabe. */
    clockOff: report?.clock === "failed" ? offset : null,
    clockKnown: offset !== null,
    dropped: net === "offline" && neighbors === 0,
    retrying: secs ? `Tentando de novo em ${secs}s.` : "Tentando de novo…",
  };
}

/** As etapas de rede do diagnóstico, na ordem em que uma depende da outra. */
export function netSteps(view: NetView): Step[] {
  const { relay, dht, neighbors, offline, blocked, clockOff, clockKnown, dropped, retrying } = read(view);

  const internet = ((): Result => {
    if (offline) {
      return { state: "failed", detail: "O Windows diz que este PC está sem internet.", tip: NO_INTERNET };
    }
    if (relay === "ok" || dht === "ok") return { state: "ok", detail: "Este PC chega na internet." };
    if (blocked) return { state: "failed", detail: "Nenhum serviço de fora respondeu.", tip: BLOCKED };
    return { state: "pending", detail: "Testando…" };
  })();

  const clock = ((): Result => {
    if (clockOff !== null) {
      return {
        state: "failed",
        detail: `Está ${clockOffsetText(clockOff)}. ${CLOCK_WHY}`,
        tip: CLOCK_FIX,
        clock: true,
      };
    }
    if (clockKnown) return { state: "ok", detail: "A hora está certa." };
    return { state: "waiting", detail: "Conferindo a hora. Se ela estiver errada, o app não acha a galera." };
  })();

  const reserve = ((): Result => {
    if (relay === "ok") {
      return { state: "ok", detail: "Conectado. Se a conexão direta não rolar, a conversa passa por ele." };
    }
    if (relay === "failed") {
      return {
        state: "failed",
        detail: "O servidor de reserva do iroh não respondeu.",
        tip: "Algum firewall ou antivírus pode estar barrando o Jambo Talk. Libere o app e teste de novo.",
      };
    }
    return { state: "pending", detail: "Testando…" };
  })();

  const phonebook = ((): Result => {
    if (dht === "ok") {
      return { state: "ok", detail: `A DHT respondeu: ${view.report?.dhtNodes ?? 0} nós encontrados.` };
    }
    if (dht === "failed") {
      return {
        state: "failed",
        detail: "A DHT do BitTorrent não respondeu nesta rede, então o app não acha o grupo por ela.",
        tip: `${FIREWALL} Se continuar, o roteador ou o provedor deve estar barrando o tráfego UDP: teste em outra rede, tipo o 4G do celular.`,
      };
    }
    return { state: "pending", detail: "Procurando nós da DHT…" };
  })();

  const friends = ((): Result => {
    if (neighbors > 0) {
      return { state: "ok", detail: `Conectado a ${neighbors === 1 ? "1 amigo" : `${neighbors} amigos`}.` };
    }
    if (dropped) {
      return {
        state: "failed",
        detail: `A conexão com o grupo caiu. ${retrying}`,
        tip: view.report?.lastError ?? undefined,
      };
    }
    return {
      state: "waiting",
      detail: "Procurando a galera. Se ninguém mais estiver com o app aberto, é normal ficar aqui: não é erro.",
    };
  })();

  return [
    { title: "Internet", ...internet },
    { title: "Relógio do Windows", ...clock },
    { title: "Servidor de reserva", ...reserve },
    { title: "Lista telefônica (DHT)", ...phonebook },
    { title: "Grupo", ...friends },
  ];
}

/**
 * O aviso que cabe agora, ou `null`. Com alguém conectado só o relógio
 * incomoda: o resto o app já contornou. Sem internet vem antes de tudo,
 * porque todo o resto falha junto.
 */
export function netNotice(view: NetView): Notice | null {
  if (!view.report) return null;
  const { dht, neighbors, offline, blocked, clockOff, dropped, retrying } = read(view);
  const alone = neighbors === 0;

  if (offline && alone) {
    return { id: "internet", title: "Este PC está sem internet", text: NO_INTERNET, actions: ["retry"] };
  }
  if (clockOff !== null) {
    return {
      id: "relogio",
      title: `O relógio deste PC está ${clockOffsetText(clockOff)}`,
      text: `${CLOCK_WHY} ${CLOCK_FIX}`,
      actions: ["clock", "retry"],
    };
  }
  if (alone && blocked) {
    return { id: "bloqueio", title: "Nada de fora respondeu", text: BLOCKED, actions: ["retry", "details"] };
  }
  if (dropped) {
    return { id: "caiu", title: "A conexão com o grupo caiu", text: retrying, actions: ["retry", "details"] };
  }
  if (alone && dht === "failed") {
    return {
      id: "dht",
      title: "Esta rede está barrando a busca do grupo",
      text: `${FIREWALL} Se continuar, tente outra rede.`,
      actions: ["retry", "details"],
    };
  }
  if (view.searchingLong) {
    return {
      id: "ninguem",
      title: "Ainda não achei ninguém",
      text: "Pode ser que ninguém esteja com o app aberto. Se tem gente online, confira se o código do grupo é igual ao deles.",
      actions: ["retry", "details"],
      calm: true,
    };
  }
  return null;
}

/** "3 minutos adiantado", "2 horas atrasado". Positivo é adiantado. */
function clockOffsetText(secs: number): string {
  const side = secs > 0 ? "adiantado" : "atrasado";
  const abs = Math.abs(secs);
  const [value, one, many] =
    abs >= 86_400
      ? [abs / 86_400, "dia", "dias"]
      : abs >= 3600
        ? [abs / 3600, "hora", "horas"]
        : [abs / 60, "minuto", "minutos"];
  const n = Math.max(1, Math.round(value as number));
  return `${n} ${n === 1 ? one : many} ${side}`;
}
