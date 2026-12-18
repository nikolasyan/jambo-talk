/**
 * A chamada de voz: microfone, malha WebRTC e quem está falando.
 *
 * As telas só leem este estado e chamam `join`, `leave`, `toggleMute` e
 * `toggleDeafen`. Quem conversa com o WebRTC e com o Rust é este arquivo.
 */
import { commands, type MemberView } from "../api";
import { getMicrophone, setAudioEnabled, stopStream } from "../rtc/media";
import { Mesh } from "../rtc/mesh";
import { SpeakingMeter } from "../rtc/speaking";
import { group } from "./group.svelte";
import { profile } from "./profile.svelte";

class CallStore {
  /** Canal em que você está, ou `null`. */
  channel = $state<string | null>(null);
  muted = $state(false);
  deafened = $state(false);
  joining = $state(false);
  error = $state<string | null>(null);
  /** Áudio de cada pessoa conectada, pelo id. */
  remote = $state.raw<Record<string, MediaStream>>({});
  /** Quem está falando agora, pelo id. */
  speaking = $state.raw<Record<string, boolean>>({});

  private local: MediaStream | null = null;
  private mesh: Mesh | null = null;
  private mutedBeforeDeafen = false;
  private meter = new SpeakingMeter((id, on) => {
    this.speaking = { ...this.speaking, [id]: on };
  });

  async join(channel: string): Promise<void> {
    if (this.channel === channel || this.joining) return;
    this.joining = true;
    this.error = null;
    try {
      if (this.channel) await this.leave();
      try {
        this.local = await getMicrophone();
      } catch {
        this.error = "Não consegui usar o microfone. Confira se ele está ligado e liberado pro app.";
        return;
      }
      setAudioEnabled(this.local, !this.muted);
      this.meter.watch(profile.id, this.local);
      this.mesh = new Mesh(profile.id, group.iceServers, this.local, {
        send: (to, payload) => {
          commands.signalSend(to, payload).catch((e) => console.warn("[rtc] envio", e));
        },
        onStream: (id, stream) => {
          this.remote = { ...this.remote, [id]: stream };
          this.meter.watch(id, stream);
        },
        onClosed: (id) => {
          const { [id]: _, ...rest } = this.remote;
          this.remote = rest;
          this.meter.unwatch(id);
        },
      });
      await commands.channelJoin(channel);
      await this.publishMedia();
      this.channel = channel;
      this.reconcile(group.members);
    } catch (e) {
      this.error = String(e);
      this.teardown();
    } finally {
      this.joining = false;
    }
  }

  async leave(): Promise<void> {
    this.teardown();
    this.channel = null;
    await commands.channelLeave().catch((e) => console.warn("[call] sair", e));
  }

  async toggleMute(): Promise<void> {
    if (this.deafened) {
      await this.toggleDeafen();
      return;
    }
    this.muted = !this.muted;
    setAudioEnabled(this.local, !this.muted);
    await this.publishMedia();
  }

  /** Desligar o áudio também desliga o microfone, como no Discord. */
  async toggleDeafen(): Promise<void> {
    this.deafened = !this.deafened;
    if (this.deafened) {
      this.mutedBeforeDeafen = this.muted;
      this.muted = true;
    } else {
      this.muted = this.mutedBeforeDeafen;
    }
    setAudioEnabled(this.local, !this.muted);
    await this.publishMedia();
  }

  /** Abre e fecha conexões conforme a lista de membros muda. */
  reconcile(members: MemberView[]): void {
    if (!this.mesh || !this.channel) return;
    const peers = members
      .filter((m) => !m.isMe && m.online && m.channel === this.channel)
      .map((m) => m.id);
    this.mesh.reconcile(peers);
  }

  handleSignal(from: string, payload: string): void {
    void this.mesh?.handleSignal(from, payload);
  }

  private async publishMedia(): Promise<void> {
    await commands.mediaStateSet(!this.muted, false, false).catch(() => {});
  }

  private teardown(): void {
    this.mesh?.closeAll();
    this.mesh = null;
    this.meter.clear();
    stopStream(this.local);
    this.local = null;
    this.remote = {};
    this.speaking = {};
  }
}

export const call = new CallStore();
