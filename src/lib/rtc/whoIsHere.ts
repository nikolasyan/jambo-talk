/**
 * Quem está no canal comigo, juntando o que a presença diz com o que a voz
 * mostra. Lógica pura, sem WebRTC nem tela.
 *
 * A presença viaja pelo gossip e a voz vai direto de um PC pro outro. Se o
 * gossip engasga, o Rust marca a pessoa como offline depois de uns segundos,
 * mesmo com a voz perfeita. Então offline, sozinho, não quer dizer que saiu:
 * enquanto a voz estiver de pé, a pessoa fica "segurada" no canal. Sair de
 * verdade é estar online em outro lugar, ou offline e sem voz.
 */
import type { MemberView } from "../api";

export type Here = {
  /** Quem está no canal, sem contar você. Inclui os segurados. */
  ids: Set<string>;
  /** Dos que estão aí, quem só continua pela voz. */
  held: Set<string>;
};

export function whoIsHere(
  members: Pick<MemberView, "id" | "isMe" | "online" | "channel">[],
  channel: string,
  before: Here | null,
  voiceUp: (id: string) => boolean,
): Here {
  const here: Here = { ids: new Set(), held: new Set() };
  for (const { id, isMe, online, channel: at } of members) {
    if (isMe) continue;
    if (online && at === channel) {
      here.ids.add(id);
    } else if (!online && before?.ids.has(id) && voiceUp(id)) {
      here.ids.add(id);
      here.held.add(id);
    }
  }
  return here;
}
