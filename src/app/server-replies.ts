import { AtlasError } from "../atlas/files";
import { refusalCode } from "../move/error";
import { isObject } from "../util/json";
import { redact } from "../util/redact";

/** How the runtime answers a command: a response with its request id, or an error the window can name. */
export interface ReplySink {
  send(message: unknown): void;
}

export function requestIdOf(command: Record<string, unknown>): string | undefined {
  return typeof command.requestId === "string" ? command.requestId : undefined;
}

export function respond(sink: ReplySink, requestId: string | undefined, data: unknown): void {
  if (!requestId) {
    sink.send(data);
    return;
  }
  sink.send({
    type: "response",
    requestId,
    ...(isObject(data) ? data : { data }),
  });
}

export function respondError(
  sink: ReplySink,
  requestId: string | undefined,
  message: string,
): void {
  sink.send({
    type: "response",
    ...(requestId ? { requestId } : {}),
    ok: false,
    error: redact(message),
  });
}

export function fail(sink: ReplySink, requestId: string | undefined) {
  return (error: unknown): void => {
    const message = error instanceof Error ? error.message : String(error);
    if (error instanceof AtlasError) {
      const { code, revision } = error;
      if (requestId) respond(sink, requestId, { ok: false, error: code, code, revision });
      else sink.send({ type: "error", code, message });
      return;
    }
    const code = refusalCode(error);
    if (code && requestId) {
      respond(sink, requestId, { ok: false, error: redact(message), code });
      return;
    }
    if (requestId) respondError(sink, requestId, message);
    else sink.send({ type: "error", code: "invalid_input", message });
  };
}
