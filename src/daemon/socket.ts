import {
  DAEMON_RELEASE_CLOSE_CODE,
  DAEMON_RESTART_CLOSE_CODE,
} from "../../shared/daemon-protocol.cjs";
import { isObject } from "../util/json";
import { commandIssue, isWireCommand, MAX_COMMAND_BYTES } from "./command-check";
import {
  controlFrame,
  failedResponse,
  invalidInput,
  messageFrame,
  streamError,
  streamHello,
} from "./wire";
import type { Workspace } from "./workspace";

export interface SocketData {
  workspace: Workspace;
  clientId: string;
  epoch: string;
  /** Cursor the client last saw, when it continues an earlier connection. */
  after?: string;
  detach?: (released: boolean) => void;
}

/** A client this far behind is disconnected; it reconnects and resumes from its cursor. */
const BACKPRESSURE_LIMIT_BYTES = 32 * 1024 * 1024;
const GOING_AWAY = 1001;

/**
 * The bidirectional transport of one workspace. Frames from the daemon are
 * `{"cursor":N,"message":{...}}` (or without a cursor for stream control); frames from the
 * client are `{"command":{...}}`. The producer never waits for a slow reader.
 */
export function socketHandlers(): Bun.WebSocketHandler<SocketData> {
  return {
    maxPayloadLength: MAX_COMMAND_BYTES,
    backpressureLimit: BACKPRESSURE_LIMIT_BYTES,
    closeOnBackpressureLimit: true,
    idleTimeout: 120,
    sendPings: true,
    perMessageDeflate: false,
    open(ws) {
      const { workspace, clientId, epoch, after } = ws.data;
      const resumption = workspace.resume(after, clientId);
      ws.send(controlFrame(streamHello(epoch, workspace.info().cursor, resumption)));
      for (const entry of resumption.entries) ws.send(messageFrame(entry.cursor, entry.line));
      ws.data.detach = workspace.attach({
        clientId,
        deliver: (entry) => {
          ws.send(messageFrame(entry.cursor, entry.line));
        },
        close: (restarting) =>
          restarting
            ? ws.close(DAEMON_RESTART_CLOSE_CODE, "service restart")
            : ws.close(GOING_AWAY, "workspace closed"),
      });
    },
    message(ws, raw) {
      const { workspace, clientId } = ws.data;
      let frame: unknown;
      try {
        frame = typeof raw === "string" ? JSON.parse(raw) : undefined;
      } catch {
        frame = undefined;
      }
      if (!isObject(frame) || !("command" in frame)) {
        ws.send(controlFrame(streamError('expected a JSON text frame {"command":{...}}')));
        return;
      }
      const command = frame.command;
      if (isWireCommand(command)) {
        workspace.command(command, clientId);
        return;
      }
      const issue = commandIssue(command);
      if (issue === null) return;
      workspace.reply(
        clientId,
        issue.requestId === undefined
          ? invalidInput(issue.message)
          : failedResponse(issue.requestId, issue.message),
      );
    },
    close(ws, code) {
      ws.data.detach?.(code === DAEMON_RELEASE_CLOSE_CODE);
    },
  };
}
