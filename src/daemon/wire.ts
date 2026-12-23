import type { ComputerStep, ComputersState } from "../../shared/computers";
import {
  DAEMON_NAME,
  DAEMON_PROTOCOL_VERSION,
  formatCursor,
} from "../../shared/daemon-protocol.cjs";
import type { FlamewakeStatus, FlamewakeTell } from "../../shared/flamewake";
import type { Move } from "../../shared/moves";
import type { ServerLinkState } from "../../shared/server";
import { redact } from "../util/redact";

/**
 * Every message the daemon itself puts on the wire, next to the ones it relays from a
 * runtime. docs-check holds the `type` and `code` literals of this file against the
 * "Service messages" and "Errors" tables of docs/PROTOCOL.md, in both directions.
 */

export type ResumeFailure = "invalid_cursor" | "epoch_changed" | "cursor_expired";

export interface ResumeOutcome {
  resumed: boolean;
  reason?: ResumeFailure;
}

/** A runtime stopped without being asked to; the next command starts it again. */
export function agentExit(
  code: number | null,
  signal: string | null,
  message?: string,
): Record<string, unknown> {
  return {
    type: "agent.exit",
    code,
    ...(signal ? { signal } : {}),
    ...(message ? { message: redact(message) } : {}),
  };
}

export function protocolError(): Record<string, unknown> {
  return { type: "error", code: "protocol", message: "agent sent invalid JSON" };
}

export function invalidInput(message: string): Record<string, unknown> {
  return { type: "error", code: "invalid_input", message };
}

export function failedResponse(requestId: string, error: string): Record<string, unknown> {
  return { type: "response", requestId, ok: false, error: redact(error) };
}

/** Opens every stream: where it starts and whether it continues an earlier one. */
export function streamHello(
  epoch: string,
  cursor: number,
  outcome: ResumeOutcome,
): Record<string, unknown> {
  return {
    type: "stream.hello",
    protocolVersion: DAEMON_PROTOCOL_VERSION,
    epoch,
    cursor,
    resumed: outcome.resumed,
    ...(outcome.reason ? { reason: outcome.reason } : {}),
  };
}

/** The other computer does not open the folder; its runtime here ends. */
export function computerFolder(message: string): Record<string, unknown> {
  return { type: "error", code: "computer_folder", message: redact(message) };
}

export function computersChanged(state: ComputersState) {
  return { type: "computers.changed", ...state };
}

export function computersStep(host: string, step: ComputerStep) {
  return { type: "computers.step", host, step };
}

export function movesChanged(moves: Move[]) {
  return { type: "computers.moves.changed", moves };
}

export function flamewakeChanged(state: FlamewakeStatus) {
  return { type: "flamewake.changed", ...state };
}

export function flamewakeTell(tell: FlamewakeTell) {
  return { type: "flamewake.tell", tell };
}

/** The link of this computer to its server changed; sent to every open workspace. */
export function linkChanged(state: ServerLinkState): Record<string, unknown> {
  return { type: "link.changed", state };
}

/** A frame the daemon could not read; the connection stays open. */
export function streamError(message: string): Record<string, unknown> {
  return { type: "stream.error", code: "invalid_frame", message };
}

/** The one line `host start` prints on stdout once it listens. It carries no secret. */
export function daemonReady(url: string, profile: string): Record<string, unknown> {
  return { type: "daemon.ready", name: DAEMON_NAME, pid: process.pid, url, profile };
}

/** WebSocket frame of a relayed message: the runtime line is embedded without re-encoding. */
export function messageFrame(cursor: number, line: string): string {
  return `{"cursor":${cursor},"message":${line}}`;
}

/** WebSocket frame of a message that has no place in the replay ring. */
export function controlFrame(message: Record<string, unknown>): string {
  return JSON.stringify({ message });
}

/** Server-sent event of a relayed message; its id is the cursor a reconnect resumes from. */
export function sseMessage(epoch: string, cursor: number, line: string): string {
  return `id: ${formatCursor(epoch, cursor)}\nevent: message\ndata: ${line}\n\n`;
}
