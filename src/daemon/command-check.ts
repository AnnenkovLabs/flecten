import commandTypes from "../../shell/agent-commands.json";
import { SANDBOX_WAIT_MS } from "../sandbox/setup";
import { isObject } from "../util/json";

/** The largest command a client may send, as on the sidecar pipe. */
export const MAX_COMMAND_BYTES = 4 * 1024 * 1024;

const KNOWN: ReadonlySet<string> = new Set(commandTypes);

export interface WireCommand {
  type: string;
  requestId?: string;
  [field: string]: unknown;
}

/**
 * A sandbox is checked out (3 min) and set up (30 min) before `sandboxes.create` answers, and
 * `sandboxes.apply` walks the whole repository: every hop has to wait that long for them.
 */
export function commandTimeout(type: unknown, otherwise: number) {
  if (type === "vr.scene" || type === "voice.speak") return Math.max(otherwise, 125_000);
  // An environment for Python, its packages and about 400 MB of voices.
  if (type === "voice.speech.prepare") return 16 * 60_000;
  if (type === "computers.pair") return 60_000;
  if (type === "computers.ssh" || type === "computers.update") return 600_000;
  // Both ask a runtime, on a computer that may be far away, to look through a repository.
  if (type === "computers.move" || type === "computers.move.look") return 3 * 60_000;
  if (type === "chat.move.pack") return 11 * 60_000;
  // The hooks of the project run inside a commit, and a push may take 5 min.
  if (type === "git.run") return 19 * 60_000;
  // Installing or updating an extension downloads it.
  if (type === "browser.library") return 4 * 60_000;
  // A sandbox (33 min) and then `gh pr checkout` and the fetch of the base, up to 5 min each.
  if (type === "pulls.checkout") return 44 * 60_000;
  const long = [
    "chat.move.land",
    "chat.move.landed",
    "sandboxes.apply",
    "sandboxes.create",
    "sandboxes.enter",
  ];
  return typeof type === "string" && long.includes(type) ? SANDBOX_WAIT_MS + 60_000 : otherwise;
}

export interface CommandIssue {
  message: string;
  /** Present when the caller can still be answered with a `response`. */
  requestId?: string;
}

/**
 * The envelope rules every client meets before a command reaches a runtime: an object, a
 * known `type`, a string `requestId`. The runtime validates every field again at its own
 * boundary; this check only keeps a request from waiting on a reply that cannot come.
 */
export function commandIssue(command: unknown): CommandIssue | null {
  if (!isObject(command)) return { message: "command must be an object" };
  if (command.requestId !== undefined && typeof command.requestId !== "string") {
    return { message: "requestId must be a string" };
  }
  const requestId = typeof command.requestId === "string" ? command.requestId : undefined;
  const issue = (message: string): CommandIssue => ({
    message,
    ...(requestId === undefined ? {} : { requestId }),
  });
  if (typeof command.type !== "string" || command.type.length === 0) {
    return issue("command type is required");
  }
  if (command.type === "lines.event") return issue("lines.event is for the daemon only");
  if (!KNOWN.has(command.type)) return issue(`unknown command: ${command.type}`);
  return null;
}

export function isWireCommand(command: unknown): command is WireCommand {
  return commandIssue(command) === null;
}
