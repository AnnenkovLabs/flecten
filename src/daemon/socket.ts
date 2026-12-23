import {
  DAEMON_RELEASE_CLOSE_CODE,
  DAEMON_RESTART_CLOSE_CODE,
} from "../../shared/daemon-protocol.cjs";
import { RemoteVisibilityFrameSchema } from "../../shared/remote";
import { LINES_COMMANDS } from "../app/lines-handlers";
import { isObject } from "../util/json";
import { commandIssue, isWireCommand, MAX_COMMAND_BYTES } from "./command-check";
import type { LinesObserver } from "./lines";
import { emptyLinesState } from "./lines-empty";
import type { Connection } from "./remote/devices";
import {
  controlFrame,
  failedResponse,
  invalidInput,
  messageFrame,
  streamError,
  streamHello,
} from "./wire";
import type { Workspace, WorkspaceSink } from "./workspace";

export interface SocketData {
  workspace: Workspace;
  clientId: string;
  epoch: string;
  /** Cursor the client last saw, when it continues an earlier connection. */
  after?: string;
  connect?: (close: () => void) => Connection;
  connection?: Connection;
  sink?: WorkspaceSink;
  level?: string;
  unsubscribe?: () => void;
  detach?: (released: boolean) => void;
}

/** A client this far behind is disconnected; it reconnects and resumes from its cursor. */
const BACKPRESSURE_LIMIT_BYTES = 32 * 1024 * 1024;
const GOING_AWAY = 1001;

/**
 * The bidirectional transport of one workspace. Frames from the daemon are
 * `{"cursor":N,"message":{...}}` (or without a cursor for stream control); frames from the
 * client are `{"command":{...}}`, with `"again":true` when it does not know whether the command
 * arrived over an earlier connection. The producer never waits for a slow reader.
 */
const commands: ReadonlySet<string> = new Set(LINES_COMMANDS);
export function socketHandlers(lines?: LinesObserver): Bun.WebSocketHandler<SocketData> {
  return {
    maxPayloadLength: MAX_COMMAND_BYTES,
    backpressureLimit: BACKPRESSURE_LIMIT_BYTES,
    closeOnBackpressureLimit: true,
    idleTimeout: 120,
    sendPings: true,
    perMessageDeflate: false,
    open(ws) {
      const { workspace, clientId, epoch, after } = ws.data;
      if (ws.data.connect)
        ws.data.connection = ws.data.connect(() => ws.close(GOING_AWAY, "device disconnected"));
      const resumption = workspace.resume(after, clientId);
      ws.send(controlFrame(streamHello(epoch, workspace.info().cursor, resumption)));
      for (const entry of resumption.entries) ws.send(messageFrame(entry.cursor, entry.line));
      ws.data.sink = {
        clientId,
        local: !ws.data.connect,
        live(line, level) {
          const frame = `{"message":${line}}`;
          if (level && ws.getBufferedAmount() > 0) {
            ws.data.level = frame;
            return;
          }
          if (level) delete ws.data.level;
          ws.send(frame);
        },
        deliver: (entry) => {
          ws.send(messageFrame(entry.cursor, entry.line));
        },
        close: (restarting) =>
          restarting
            ? ws.close(DAEMON_RESTART_CLOSE_CODE, "service restart")
            : ws.close(GOING_AWAY, "workspace closed"),
      };
      ws.data.detach = workspace.attach(ws.data.sink);
    },
    drain(ws) {
      if (ws.data.level) {
        ws.send(ws.data.level);
        delete ws.data.level;
      }
    },
    message(ws, raw) {
      const { workspace, clientId } = ws.data;
      let frame: unknown;
      try {
        frame = typeof raw === "string" ? JSON.parse(raw) : undefined;
      } catch {
        frame = undefined;
      }
      if (ws.data.connection) {
        const visibility = RemoteVisibilityFrameSchema.safeParse(frame);
        if (visibility.success) {
          ws.data.connection.visible = visibility.data.remote.visible;
          if (visibility.data.remote.visible) ws.data.connection.activity?.();
          return;
        }
      }
      if (!isObject(frame) || !("command" in frame)) {
        ws.send(controlFrame(streamError('expected a JSON text frame {"command":{...}}')));
        return;
      }
      const command = frame.command;
      if (isWireCommand(command)) {
        const id = command.requestId;
        // Repeated after a lost network, although the first one did arrive.
        if (id && frame.again === true && workspace.awaits(id)) return;
        if (lines && id && commands.has(command.type) && workspace !== lines.home) {
          void (async () => {
            // A profile that never used Lines has an empty state; asking must not open a home.
            if (command.type === "lines.state" && !lines.home && lines.wake)
              return workspace.reply(clientId, {
                type: "response",
                requestId: id,
                ok: true,
                ...emptyLinesState(),
              });
            const home = lines.home ?? (await lines.wake?.().catch(() => undefined));
            if (!home || home === workspace) return workspace.command(command, clientId);
            if (!ws.data.unsubscribe) {
              const notify = (message: Record<string, unknown>) =>
                workspace.reply(clientId, message);
              lines.listeners.add(notify);
              ws.data.unsubscribe = () => lines.listeners.delete(notify);
            }
            await home
              .request(command, 30000)
              .then((line) => workspace.reply(clientId, JSON.parse(line)))
              .catch((error) => workspace.reply(clientId, failedResponse(id, String(error))));
          })();
          return;
        }
        workspace.command(command, clientId, ws.data.sink);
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
      ws.data.unsubscribe?.();
      ws.data.connection?.detach();
      ws.data.detach?.(code === DAEMON_RELEASE_CLOSE_CODE);
    },
  };
}
