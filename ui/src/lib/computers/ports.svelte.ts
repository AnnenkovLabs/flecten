import { openLink } from "../link-tags/open";
import { type ComputerPort, call } from "./api";

/** The dev servers of one computer, and those opened here. */
export class Ports {
  list = $state.raw<ComputerPort[]>();
  error = $state("");
  /** The port being opened or closed. */
  busy = $state<number>();

  constructor(private readonly id: () => string) {}

  async load(): Promise<void> {
    await this.#try(async () => {
      this.list = (await call("computers.ports", { id: this.id() })).ports;
    });
  }

  async open(port: number): Promise<void> {
    this.busy = port;
    await this.#try(async () => {
      let local = this.list?.find((entry) => entry.port === port)?.local;
      if (!local) {
        local = (await call("computers.ports.open", { id: this.id(), port })).local;
        this.#set(port, local);
      }
      openLink(`http://localhost:${local}`, true);
    });
    this.busy = undefined;
  }

  async close(port: number): Promise<void> {
    this.busy = port;
    await this.#try(async () => {
      await call("computers.ports.close", { id: this.id(), port });
      this.#set(port, undefined);
    });
    this.busy = undefined;
  }

  #set(port: number, local: number | undefined): void {
    this.list = this.list?.map((entry) => (entry.port === port ? { ...entry, local } : entry));
  }

  async #try(action: () => Promise<void>): Promise<void> {
    this.error = "";
    try {
      await action();
    } catch (error) {
      this.error = error instanceof Error ? error.message : String(error);
    }
  }
}
