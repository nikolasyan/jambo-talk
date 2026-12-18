/** O próprio perfil: id, nome, foto e o código do grupo salvo neste PC. */
import { commands, type ProfileView } from "../api";

class ProfileStore {
  id = $state("");
  name = $state<string | null>(null);
  avatar = $state<string | null>(null);
  groupCode = $state<string | null>(null);

  async load(): Promise<void> {
    this.apply(await commands.profileGet());
  }

  async save(name: string, avatar: string | null): Promise<void> {
    this.apply(await commands.profileSave(name, avatar));
  }

  /** Entra no grupo do código. Trocar de código troca de grupo. */
  async setGroupCode(code: string): Promise<void> {
    this.apply(await commands.groupCodeSet(code));
  }

  private apply(p: ProfileView): void {
    this.groupCode = p.groupCode;
    this.id = p.id;
    this.name = p.name;
    this.avatar = p.avatar;
  }
}

export const profile = new ProfileStore();
