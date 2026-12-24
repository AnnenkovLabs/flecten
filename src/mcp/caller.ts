import { SdkError, SdkErrorCode, type Tool } from "@modelcontextprotocol/client";
import declined from "../../prompts/mcp-sign-in-declined.md" with { type: "text" };
import type { McpConnection } from "./connection";
import { ELICITATION_WAIT_MS, type McpElicitationBroker } from "./elicitation";
import { mcpProblem } from "./problem";
import { callFailed } from "./sdk-connection";
import { type McpCallToolResult, type McpToolCaller, mcpToolTitle } from "./tools";

/** The inactivity limit of one call, stopped while the person answers a question of this server. */
function idleDeadline(
  signal: AbortSignal,
  timeoutMs: number,
  server: string,
  broker: McpElicitationBroker | undefined,
) {
  const controller = new AbortController();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const restart = () => {
    clearTimeout(timer);
    if (broker?.pending().some((request) => request.server === server)) return;
    timer = setTimeout(
      () => controller.abort(new SdkError(SdkErrorCode.RequestTimeout, "Request timed out")),
      timeoutMs,
    );
  };
  const unsubscribe = broker?.onChange(restart);
  restart();
  return {
    signal: AbortSignal.any([signal, controller.signal]),
    progress: restart,
    close() {
      clearTimeout(timer);
      unsubscribe?.();
    },
  };
}

export function callerFor(
  connection: McpConnection,
  definition: Tool,
  broker?: McpElicitationBroker,
  interactive = true,
): McpToolCaller {
  // A server's schema mismatch must not turn a completed mutation into a retryable failure.
  // The SDK still validates the MCP result envelope; inputs are checked before execution.
  const { outputSchema: _ignored, ...toolDefinition } = definition;
  const callOnce: McpToolCaller["callTool"] = async (name, args, options) => {
    if (connection.sdk === undefined) await connection.health?.reconnect();
    const client = connection.sdk;
    if (client === undefined) {
      throw new Error(
        `MCP server ${connection.id} is not connected${connection.status.error ? `: ${connection.status.error}` : ""}`,
      );
    }
    const deadline = idleDeadline(options.signal, options.timeoutMs, connection.id, broker);
    // The deadline above is the real limit; this one only ends a call nothing else would.
    const ceiling = (options.maxTotalTimeoutMs ?? options.timeoutMs) + ELICITATION_WAIT_MS;
    try {
      return await client.callTool(
        { name, arguments: args, ...(options.meta ? { _meta: options.meta } : {}) },
        {
          signal: deadline.signal,
          timeout: ceiling,
          maxTotalTimeout: ceiling,
          onprogress: () => {
            deadline.progress();
            options.onProgress?.();
          },
          toolDefinition,
        },
      );
    } catch (error) {
      callFailed(connection, client, error);
      throw error;
    } finally {
      deadline.close();
    }
  };
  const needsSignIn = (error: unknown) =>
    (connection.sdk
      ? mcpProblem(error, { config: connection.config }).kind
      : connection.status.problem?.kind) === "sign_in";

  return {
    async callTool(name, args, options): Promise<McpCallToolResult> {
      try {
        return await callOnce(name, args, options);
      } catch (error) {
        if (!interactive || !broker || options.signal.aborted || !needsSignIn(error)) throw error;
        // Answered by the runtime once the person has signed in and the server is ready.
        const answer = await broker.signIn(
          connection.id,
          mcpToolTitle(definition),
          AbortSignal.any([options.signal, AbortSignal.timeout(ELICITATION_WAIT_MS)]),
        );
        if (answer.action !== "accept") {
          options.signal.throwIfAborted();
          throw new Error(declined.trim().replace("{{server}}", () => connection.id));
        }
        return callOnce(name, args, options);
      }
    },
  };
}
