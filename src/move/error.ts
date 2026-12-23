import type { MoveErrorCode } from "../../shared/moves";
import { DaemonError } from "../daemon/problem";

/** A refusal with a code a client can translate; `chat_moved` answers a turn on a chat that left. */
export class MoveError extends Error {
  constructor(
    readonly code: MoveErrorCode | "chat_moved",
    message: string,
    options?: ErrorOptions,
  ) {
    super(message, options);
    this.name = "MoveError";
  }
}

/** The code a runtime sends beside the message of a failed command. */
export const refusalCode = (error: unknown): string | undefined =>
  error instanceof MoveError ? error.code : error instanceof DaemonError ? error.reason : undefined;

/** After these commands the session list reads differently. */
export const LIST_CHANGES: ReadonlySet<string> = new Set(["chat.move.land", "chat.move.settle"]);
