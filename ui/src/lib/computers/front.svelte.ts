import { setComposerProject } from "../composer/drafts.svelte";
import { sendAgent } from "../desktop";
import { placeKey } from "../place";
import type { Reconnect } from "../run/reconnect";
import { computers } from "./store.svelte";

/** The folder in front: where it lives, and the way back when that computer was out of reach. */
export class Front {
  location = $state<string | undefined>();
  /** Place key of the folder, for everything that remembers or compares folders. */
  key = $state("");
  readonly computer = $derived(computers.find(this.location));
  /** The computer of this folder, while it cannot be reached. */
  readonly away = $derived(this.computer?.status === "online" ? undefined : this.computer);

  constructor(private readonly reconnect: Reconnect) {}

  at(cwd: string, location?: string | null): void {
    this.location = location ?? undefined;
    this.key = placeKey(cwd, this.location);
    setComposerProject(this.key);
  }

  /** True when the folder is on an added computer: losing its link is not losing the core. */
  get elsewhere(): boolean {
    return Boolean(this.location && this.location !== "server");
  }

  /**
   * Asks for the folder's state again; the open chat is reread when it answers. False when the
   * attempts after unplanned drops are spent.
   */
  rejoin(planned = true): boolean {
    return this.reconnect.schedule(() => void sendAgent({ type: "hello" }), planned);
  }
}
