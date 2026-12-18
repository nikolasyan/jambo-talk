/** Acesso ao microfone. Câmera e tela entram nos próximos sprints. */

/** Pede o microfone, com cancelamento de eco, ruído e ganho do navegador. */
export function getMicrophone(): Promise<MediaStream> {
  return navigator.mediaDevices.getUserMedia({
    audio: {
      echoCancellation: true,
      noiseSuppression: true,
      autoGainControl: true,
    },
    video: false,
  });
}

/** Para todas as trilhas, o que apaga a luz de "microfone em uso". */
export function stopStream(stream: MediaStream | null): void {
  stream?.getTracks().forEach((track) => track.stop());
}

/** Liga ou desliga o áudio enviado, sem fechar o microfone. */
export function setAudioEnabled(stream: MediaStream | null, enabled: boolean): void {
  stream?.getAudioTracks().forEach((track) => (track.enabled = enabled));
}
