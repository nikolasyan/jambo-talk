/** Conferir e testar a saída de som escolhida. */

type Sink = HTMLAudioElement & { setSinkId(id: string): Promise<void> };

/** Dá erro se a saída escolhida não existe mais. `null` é a padrão do Windows. */
export async function checkSpeaker(deviceId: string | null): Promise<void> {
  await (new Audio() as Sink).setSinkId(deviceId ?? "");
}

/** Toca três notinhas na saída escolhida. Termina quando o som acaba. */
export async function playTestSound(deviceId: string | null): Promise<void> {
  const ctx = new AudioContext();
  try {
    const dest = ctx.createMediaStreamDestination();
    const audio = new Audio() as Sink;
    audio.srcObject = dest.stream;
    await audio.setSinkId(deviceId ?? "");
    await audio.play();
    const start = ctx.currentTime + 0.05;
    [523, 659, 784].forEach((hz, i) => {
      const at = start + i * 0.18;
      const note = ctx.createOscillator();
      const volume = ctx.createGain();
      note.frequency.value = hz;
      volume.gain.setValueAtTime(0, at);
      volume.gain.linearRampToValueAtTime(0.25, at + 0.02);
      volume.gain.exponentialRampToValueAtTime(0.001, at + 0.35);
      note.connect(volume).connect(dest);
      note.start(at);
      note.stop(at + 0.4);
    });
    await new Promise((done) => window.setTimeout(done, 1000));
    audio.pause();
    audio.srcObject = null;
  } finally {
    void ctx.close();
  }
}
