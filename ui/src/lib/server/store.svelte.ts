import {
  type LinkErrorCode,
  LinkErrorCodeSchema,
  type ServerLinkState,
  type ServerState,
} from "../../../../shared/server";
import { onAgentEvent } from "../desktop";
import { call } from "./api";

const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** What this computer knows about its server. Everything here stays empty until a server is linked. */
class ServerStore {
  link = $state.raw<ServerLinkState>();
  info = $state.raw<ServerState>();
  /** Plain core message of the last failed command, shown next to the control that caused it. */
  error = $state("");
  /** Why the last link attempt failed, when the core named the reason. */
  errorCode = $state<LinkErrorCode | undefined>();
  linked = $derived(!!this.link && this.link.status !== "none");
  online = $derived(this.link?.status === "online");
  #asked = false;

  /** Starts listening for link changes. Returns the detach function. */
  connect() {
    return onAgentEvent((event) => {
      if (event.type === "link.changed") this.#apply(event.state);
      else if (event.type === "status" && !this.#asked) void this.refresh();
    });
  }
  #apply(state: ServerLinkState) {
    const was = this.online;
    this.link = state;
    if (state.status === "online" && !was) void this.load();
    if (state.status === "none") this.info = undefined;
  }
  async refresh() {
    this.#asked = true;
    try {
      this.#apply((await call("link.state", {})).state);
    } catch {
      // Without a daemon there is no link; the interface stays as it is for a person without a server.
      this.#asked = false;
    }
  }
  /** The server's own state: its name, computers, projects and providers. */
  async load() {
    try {
      this.info = (await call("server.state", {})).state;
    } catch (error) {
      this.error = message(error);
    }
  }
  /** Runs one command and keeps its error for the caller; true when it worked. */
  async run(action: () => Promise<unknown>) {
    this.error = "";
    this.errorCode = undefined;
    try {
      await action();
      return true;
    } catch (error) {
      this.error = message(error);
      const event = error instanceof Error ? error.cause : undefined;
      this.errorCode = LinkErrorCodeSchema.safeParse(
        event && typeof event === "object" && "code" in event ? event.code : undefined,
      ).data;
      return false;
    }
  }
  async pair(url: string, code: string) {
    return this.run(async () => this.#apply((await call("link.connect", { url, code })).state));
  }
  async leave() {
    return this.run(async () => this.#apply((await call("link.disconnect", {})).state));
  }
  async share(paths: string[]) {
    return this.run(async () => this.#apply((await call("link.share", { paths })).state));
  }
  async move() {
    return this.run(async () => {
      this.#apply((await call("link.migrate", {})).state);
      await this.load();
    });
  }
  /** The computer a queued task waits for: the offline one that shared the task's project. */
  waitingFor(project: string) {
    return this.info?.computers.find((c) => !c.online && c.projects.some((p) => p.path === project))
      ?.name;
  }
}

export const server = new ServerStore();
