/** O próprio perfil: id, nome e foto. */
import { commands, type ProfileView } from "../api";

class ProfileStore {
  id = $state("");
  name = $state<string | null>(null);
  avatar = $state<string | null>(null);

  async load(): Promise<void> {
    this.apply(await commands.profileGet());
  }

  async save(name: string, avatar: string | null): Promise<void> {
    this.apply(await commands.profileSave(name, avatar));
  }

  private apply(p: ProfileView): void {
    this.id = p.id;
    this.name = p.name;
    this.avatar = p.avatar;
  }
}

export const profile = new ProfileStore();
