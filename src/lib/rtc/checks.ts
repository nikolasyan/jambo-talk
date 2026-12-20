/**
 * Testes de conexão que só o front consegue fazer: o STUN do WebRTC e o
 * microfone. Os testes de rede do Rust (servidor de reserva e DHT) chegam
 * prontos no `NetReport`.
 */

export type FrontCheck = {
  ok: boolean;
  detail: string;
  /** O Windows bloqueou: só resolve nas Configurações. */
  blocked?: boolean;
};

/**
 * Confere se o WebRTC descobre o endereço público deste PC pelo STUN. Sem
 * isso, a voz direta entre os PCs não sai em redes com NAT.
 */
export function checkStun(iceServers: RTCIceServer[], timeoutMs = 8000): Promise<FrontCheck> {
  return new Promise((resolve) => {
    const pc = new RTCPeerConnection({ iceServers });
    let done = false;
    const finish = (result: FrontCheck) => {
      if (done) return;
      done = true;
      window.clearTimeout(timer);
      pc.close();
      resolve(result);
    };
    const fail = {
      ok: false,
      detail: "O STUN não respondeu. A voz pode não sair em algumas redes.",
    };
    const timer = window.setTimeout(() => finish(fail), timeoutMs);
    pc.onicecandidate = ({ candidate }) => {
      if (!candidate) finish(fail);
      else if (candidate.type === "srflx") {
        finish({ ok: true, detail: "Endereço público descoberto." });
      }
    };
    pc.createDataChannel("teste");
    pc.createOffer()
      .then((offer) => pc.setLocalDescription(offer))
      .catch(() => finish(fail));
  });
}

/** Explica em português por que o microfone não abriu. */
export function micErrorText(e: unknown): string {
  const name = e instanceof DOMException ? e.name : "";
  if (name === "OverconstrainedError") return "Esse microfone não está mais conectado.";
  if (name === "NotFoundError") return "Nenhum microfone encontrado. Conecte um e teste de novo.";
  if (name === "NotAllowedError") {
    return "O Windows bloqueou o microfone. Abra Configurações › Privacidade e segurança › Microfone e ligue \"Permitir que aplicativos da área de trabalho acessem o microfone\".";
  }
  if (name === "NotReadableError") {
    return "O microfone está ocupado ou travado. Feche outros apps que usam ele (Discord, Meet) e tente de novo.";
  }
  if (name === "TimeoutError") {
    return "O microfone não respondeu. Veja se o Windows está pedindo permissão ou desconecte e conecte ele de novo.";
  }
  return `Não consegui abrir o microfone (${name || String(e)}).`;
}

/** Confere se o microfone abre. Fecha logo em seguida. */
export async function checkMicrophone(): Promise<FrontCheck> {
  try {
    const stream = await navigator.mediaDevices.getUserMedia({ audio: true, video: false });
    const label = stream.getAudioTracks()[0]?.label;
    stream.getTracks().forEach((t) => t.stop());
    return { ok: true, detail: label ? `Usando: ${label}` : "Microfone liberado." };
  } catch (e) {
    console.warn("[diagnóstico] microfone", e);
    const blocked = e instanceof DOMException && e.name === "NotAllowedError";
    return { ok: false, detail: micErrorText(e), blocked };
  }
}

