import {
  type AgentUiAction,
  type AgentUiEvent,
  type AgentUiResult,
  AgentUiResultSchema,
} from "../../../shared/agent-ui";
import type { CommandType } from "../server-handlers";
import type { Reply } from "../server-session-handlers";

const UI_TIMEOUT_MS = 8_000;
/** What only the person does: they reach the browser's saved logins and its control. */
const PERSON_ONLY: ReadonlySet<CommandType> = new Set(["browser", "browser.library"]);

interface Transport {
  /** Runs an app command through the same handler the interface uses. */
  command(type: CommandType, args: Record<string, unknown>): Promise<Reply>;
  broadcast(event: AgentUiEvent): void;
}

/** The action went out and no window took it: headless, phone only, or another project on screen. */
export class NoWindowError extends Error {
  constructor() {
    super("No Flecten window answered.");
    this.name = "NoWindowError";
  }
}

/** What tools of an agent can reach: every app command, and the open window. */
export class AgentHost {
  #transport: Transport | undefined;
  /** Feeds a watching command's output to its chat; set with the schedule service. */
  monitors: Pick<import("../schedule/service").ScheduleService, "monitor"> | undefined;
  /** Messaging between chats that work side by side; set where a person can open them. */
  peers: import("./peers/service").PeerService | undefined;
  readonly #waiting = new Map<string, (result: AgentUiResult) => void>();

  /** The server attaches itself once its handlers exist; a headless run never does. */
  attach(transport: Transport): void {
    this.#transport = transport;
  }

  get attached(): boolean {
    return this.#transport !== undefined;
  }

  async command(type: CommandType, args: Record<string, unknown> = {}): Promise<Reply> {
    if (PERSON_ONLY.has(type)) throw new Error(`Only the person can use ${type}.`);
    if (!this.#transport) throw new Error("Flecten is not open, so this action is unavailable.");
    return this.#transport.command(type, args);
  }

  /** Runs an action in the open window and returns what the window reports back. */
  async ui(
    sessionId: string,
    action: AgentUiAction,
    signal: AbortSignal,
  ): Promise<Record<string, unknown>> {
    const transport = this.#transport;
    if (!transport) throw new Error("Flecten is not open, so this action is unavailable.");
    signal.throwIfAborted();
    const id = crypto.randomUUID();
    const wait = AbortSignal.any([signal, AbortSignal.timeout(UI_TIMEOUT_MS)]);
    try {
      const result = await new Promise<AgentUiResult>((resolve, reject) => {
        this.#waiting.set(id, resolve);
        wait.addEventListener(
          "abort",
          () => reject(signal.aborted ? signal.reason : new NoWindowError()),
          { once: true },
        );
        transport.broadcast({ type: "agent.ui", id, sessionId, sentAt: Date.now(), action });
      });
      if (!result.ok) throw new Error(result.error ?? "The window could not do this.");
      return result.data ?? {};
    } finally {
      this.#waiting.delete(id);
    }
  }

  /** The `agent.ui.result` command. Answers after the first one are ignored. */
  answer(input: unknown): void {
    const result = AgentUiResultSchema.parse(input);
    this.#waiting.get(result.id)?.(result);
  }
}
