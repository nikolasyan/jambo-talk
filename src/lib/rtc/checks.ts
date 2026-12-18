/**
 * Testes de conexão que só o front consegue fazer: o STUN do WebRTC e o
 * microfone. Os testes de rede do Rust (servidor de reserva e DHT) chegam
 * prontos no `NetReport`.
 */

export type FrontCheck = { ok: boolean; detail: string };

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

/** Confere se o microfone abre. Fecha logo em seguida. */
export async function checkMicrophone(): Promise<FrontCheck> {
  try {
    const stream = await navigator.mediaDevices.getUserMedia({ audio: true, video: false });
    const label = stream.getAudioTracks()[0]?.label;
    stream.getTracks().forEach((t) => t.stop());
    return { ok: true, detail: label ? `Usando: ${label}` : "Microfone liberado." };
  } catch (e) {
    const name = e instanceof DOMException ? e.name : "";
    if (name === "NotFoundError") {
      return { ok: false, detail: "Nenhum microfone encontrado. Conecte um e teste de novo." };
    }
    if (name === "NotAllowedError") {
      return {
        ok: false,
        detail:
          "O Windows bloqueou o microfone. Abra Configurações › Privacidade › Microfone e libere os apps da área de trabalho.",
      };
    }
    return { ok: false, detail: "Não consegui abrir o microfone. Ele está sendo usado por outro app?" };
  }
}
