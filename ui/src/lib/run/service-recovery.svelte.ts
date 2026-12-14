import { t } from "../i18n.svelte";
import { toast } from "../toast.svelte";

type Phase = "idle" | "restarting" | "reconnecting" | "restored";
type Restart = () => Promise<"restarted" | "busy" | "failed">;

/** The replacement host being up is not enough. Only a workspace status can release the composer. */
export class ServiceRecovery {
  phase = $state<Phase>("idle");
  problem = $state("");
  disconnected = $state(false);
  #timer: ReturnType<typeof setTimeout> | undefined;

  get active(): boolean {
    return this.phase === "restarting" || this.phase === "reconnecting";
  }

  get blocked(): boolean {
    return this.active || this.disconnected;
  }

  async request(restart: Restart): Promise<void> {
    if (this.blocked) return;
    this.#begin("restarting");
    const result = await restart();
    // An exit can race the IPC reply. Let the actual workspace connection decide in that case.
    if (this.phase !== "restarting" || this.disconnected || result === "restarted") return;
    this.#fail(
      result === "busy"
        ? t("Finish active tasks and close running terminals before restarting.")
        : t("Could not restart the service. Try again in Settings > About."),
    );
  }

  lost(planned = false): void {
    this.disconnected = true;
    if (!this.active) this.#begin(planned ? "restarting" : "reconnecting");
    else if (!planned) this.phase = "reconnecting";
  }

  connected(): boolean {
    if (!this.disconnected) return false;
    this.disconnected = false;
    this.problem = "";
    clearTimeout(this.#timer);
    this.phase = "restored";
    this.#timer = setTimeout(() => this.reset(), 2_000);
    return true;
  }

  failed(): void {
    this.#fail(t("Could not reconnect. Your draft is still here."));
  }

  reset(): void {
    clearTimeout(this.#timer);
    this.phase = "idle";
    this.problem = "";
    this.disconnected = false;
  }

  #begin(phase: Phase): void {
    clearTimeout(this.#timer);
    this.problem = "";
    this.phase = phase;
    this.#timer = setTimeout(() => this.failed(), 45_000);
  }

  #fail(message: string): void {
    clearTimeout(this.#timer);
    this.phase = "idle";
    this.problem = message;
    if (!this.disconnected) toast.error(message);
  }
}

export const serviceRecovery = new ServiceRecovery();
