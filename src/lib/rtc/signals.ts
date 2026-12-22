/**
 * As mensagens do WebRTC entre dois membros e a caixa de espera delas.
 *
 * É normal a oferta de quem acabou de entrar chegar antes da presença dele.
 * Abrir a conexão só pela mensagem daria voz a quem não está no canal, então
 * ela espera aqui até a presença confirmar, e é entregue na ordem. Se a pessoa
 * não vier, a mensagem vence e some.
 */
import { originOf } from "./sdp";

export type MediaKind = "audio" | "cam" | "screen";

/** Quais vídeos de uma pessoa alguém quer receber. */
export type Wants = { cam: boolean; screen: boolean };

/**
 * O que a pessoa está fazendo agora que a presença não conta, ou conta devagar
 * demais. Vai inteiro a cada mudança e se repete, porque a rede perde mensagens.
 */
export type Pulse = {
  /** Só cresce: um pulso atrasado não desfaz o mais novo. */
  n: number;
  /** O microfone está aberto pelo apertar pra falar, mesmo em silêncio. */
  talking: boolean;
  /** De quem ela está vendo a tela, pelo id. */
  viewing: string[];
};

/** Um jambo que acertou alguém, como vai pra quem está no canal. */
export type Hit = {
  /** Id de quem levou. */
  at: string;
  kind: "cam" | "screen";
  /** Ponto do quadro, de 0 a 1. */
  x: number;
  y: number;
};

export type SignalMessage = {
  description?: RTCSessionDescriptionInit;
  candidate?: RTCIceCandidateInit;
  /** Qual stream é o quê, pelo id do stream. */
  media?: Record<string, MediaKind>;
  /**
   * De qual conexão do outro lado isto fala, pelo número da descrição dela. A
   * rede não garante ordem: sem isso, um "recomece" ou uma resposta atrasada
   * cai em cima da conexão que acabou de nascer. Versões até a 0.1.1 não mandam.
   */
  to?: string;
  /** Recomeçar a conexão do zero: "pedir" (o outro decide) ou "fazer". */
  reset?: "pedir" | "fazer";
  /** Quais vídeos seus eu quero receber. Sem aviso, vale tudo. */
  want?: Partial<Wants>;
  /** Fala no apertar pra falar e telas que estou vendo. Até a 0.1.2 não existe. */
  pulse?: Pulse;
  /** Acertei um jambo no quadro de alguém do canal. */
  jambo?: Hit;
};

/** Validade. A presença sai a cada 5 s, e uma oferta sem resposta volta em 10. */
export const WAIT_MS = 15_000;

/** Uma oferta traz uns 10 a 20 candidatos. */
export const MAX_PER_PERSON = 64;

/** O grupo é de até 6; a folga é pra quem trocou de PC. */
export const MAX_PEOPLE = 12;

type Waiting = { at: number; message: SignalMessage };

export class SignalInbox {
  /** Em ordem de quem falou por último. */
  private waiting = new Map<string, Waiting[]>();
  /** A última conexão fechada com cada pessoa: oferta dela é sobra. */
  private closed = new Map<string, string>();

  /** Guarda uma mensagem de quem ainda não está no canal. */
  put(from: string, message: SignalMessage, now: number): void {
    const { description } = message;
    // Uma resposta é pra uma oferta de uma conexão que não existe mais. E
    // recomeçar não faz falta: a conexão ainda vai nascer.
    if (message.jambo || message.reset || description?.type === "answer") return;
    if (!description && !message.candidate && !message.media && !message.want) return;

    let line = (this.waiting.get(from) ?? []).filter((w) => now - w.at < WAIT_MS);
    if (description) {
      const origin = originOf(description.sdp ?? "");
      if (origin && origin === this.closed.get(from)) return;
      const older = line.find((w) => w.message.description);
      // A pessoa recomeçou: o que veio da conexão anterior não serve. Na mesma
      // conexão, só a oferta mais nova vale; os candidatos continuam valendo.
      const restarted = older && originOf(older.message.description?.sdp ?? "") !== origin;
      line = restarted ? [] : line.filter((w) => w !== older);
    }
    if (line.length >= MAX_PER_PERSON) {
      // Perder um candidato só atrasa; perder a oferta impede a ligação.
      const extra = line.findIndex((w) => !w.message.description);
      line.splice(extra, 1);
    }
    line.push({ at: now, message });

    this.waiting.delete(from);
    this.waiting.set(from, line);
    for (const [id, others] of this.waiting) {
      const stale = now - others[others.length - 1].at >= WAIT_MS;
      if (stale || this.waiting.size > MAX_PEOPLE) this.waiting.delete(id);
    }
  }

  /** Entrega, na ordem, o que ainda vale dessa pessoa. */
  take(from: string, now: number): SignalMessage[] {
    const line = this.waiting.get(from) ?? [];
    this.waiting.delete(from);
    return line.filter((w) => now - w.at < WAIT_MS).map((w) => w.message);
  }

  /** A conexão com essa pessoa fechou: ofertas atrasadas dela não valem mais. */
  closing(from: string, remoteSdp: string): void {
    const origin = originOf(remoteSdp);
    if (origin) this.closed.set(from, origin);
  }
}
