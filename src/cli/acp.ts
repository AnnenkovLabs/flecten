import { createInterface } from "node:readline";
import packageJson from "../../package.json";
import type { AppService } from "../app/service";
import { isObject } from "../util/json";

interface JsonRpcRequest {
  jsonrpc: "2.0";
  id?: string | number | null;
  method: string;
  params?: unknown;
}

function writeJsonRpc(payload: Record<string, unknown>): void {
  process.stdout.write(`${JSON.stringify({ jsonrpc: "2.0", ...payload })}\n`);
}

function extractPromptText(params: unknown): string {
  if (!isObject(params)) return "";
  if (typeof params.prompt === "string") return params.prompt;
  if (Array.isArray(params.prompt)) {
    return params.prompt
      .map((block) =>
        isObject(block) && block.type === "text" && typeof block.text === "string"
          ? block.text
          : "",
      )
      .filter((entry) => entry.length > 0)
      .join("\n");
  }
  return "";
}

/**
 * Lightweight Agent Client Protocol (ACP) JSON-RPC 2.0 bridge over stdio.
 * Maps initialize, session/new, session/prompt and session/cancel directly onto AppService.
 */
export async function runAcpBridge(service: AppService, cwd: string): Promise<void> {
  const activeSessions = new Set<string>();
  const unsubscribe = service.session.subscribe((event) => {
    const sid = event.sessionId;
    if (!sid || !activeSessions.has(sid)) return;
    if (event.type === "message.delta") {
      writeJsonRpc({
        method: "session/update",
        params: {
          sessionId: sid,
          update: {
            sessionUpdate: "agent_message_chunk",
            content: { type: "text", text: event.text },
          },
        },
      });
    } else if (event.type === "tool.started") {
      writeJsonRpc({
        method: "session/update",
        params: {
          sessionId: sid,
          update: {
            sessionUpdate: "tool_call",
            toolCallId: event.call.id,
            title: event.call.name,
            status: "in_progress",
          },
        },
      });
    } else if (event.type === "tool.finished") {
      writeJsonRpc({
        method: "session/update",
        params: {
          sessionId: sid,
          update: {
            sessionUpdate: "tool_call_update",
            toolCallId: event.call.id,
            status: event.result.ok ? "completed" : "failed",
          },
        },
      });
    }
  });

  const rl = createInterface({ input: process.stdin, crlfDelay: Number.POSITIVE_INFINITY });
  const inFlight = new Set<Promise<void>>();
  try {
    for await (const rawLine of rl) {
      const line = rawLine.trim();
      if (!line) continue;
      let msg: JsonRpcRequest;
      try {
        const parsed = JSON.parse(line) as unknown;
        if (!isObject(parsed) || typeof parsed.method !== "string") continue;
        msg = parsed as unknown as JsonRpcRequest;
      } catch {
        continue;
      }

      if (msg.method === "initialize") {
        if (msg.id !== undefined) {
          writeJsonRpc({
            id: msg.id,
            result: {
              protocolVersion: 1,
              agentCapabilities: { loadSession: true },
              agentInfo: { name: "flecten", version: packageJson.version },
            },
          });
        }
        continue;
      }

      if (msg.method === "session/new") {
        const sessionId = `s_${crypto.randomUUID()}`;
        activeSessions.add(sessionId);
        if (msg.id !== undefined) {
          writeJsonRpc({ id: msg.id, result: { sessionId, cwd } });
        }
        continue;
      }

      if (msg.method === "session/cancel") {
        const sid =
          isObject(msg.params) && typeof msg.params.sessionId === "string"
            ? msg.params.sessionId
            : undefined;
        await service.session.send({
          type: "stop",
          mode: "force",
          ...(sid ? { sessionId: sid } : {}),
        });
        if (msg.id !== undefined) writeJsonRpc({ id: msg.id, result: { cancelled: true } });
        continue;
      }

      if (msg.method === "session/prompt") {
        const sid =
          isObject(msg.params) && typeof msg.params.sessionId === "string"
            ? msg.params.sessionId
            : `s_${crypto.randomUUID()}`;
        activeSessions.add(sid);
        const prompt = extractPromptText(msg.params);
        if (!prompt.trim()) {
          if (msg.id !== undefined) {
            writeJsonRpc({ id: msg.id, error: { code: -32602, message: "prompt is required" } });
          }
          continue;
        }
        const requestId = msg.id;
        const task = (async () => {
          try {
            const result = await service.session.send({ type: "run", sessionId: sid, prompt });
            if (requestId !== undefined) {
              writeJsonRpc({ id: requestId, result: { stopReason: "end_turn", result } });
            }
          } catch (error) {
            if (requestId !== undefined) {
              writeJsonRpc({
                id: requestId,
                error: {
                  code: -32000,
                  message: error instanceof Error ? error.message : String(error),
                },
              });
            }
          }
        })();
        inFlight.add(task);
        void task.finally(() => inFlight.delete(task));
        continue;
      }

      if (msg.id !== undefined) {
        writeJsonRpc({
          id: msg.id,
          error: { code: -32601, message: `Method not found: ${msg.method}` },
        });
      }
    }
    await Promise.allSettled(inFlight);
  } finally {
    await Promise.allSettled(inFlight);
    unsubscribe();
    rl.close();
  }
}
