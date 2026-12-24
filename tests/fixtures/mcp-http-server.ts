/** A small Streamable HTTP server of the 2025 protocol for tests. */
export interface McpRpc {
  id?: number | string;
  method: string;
  params?: Record<string, unknown>;
}

export interface McpFixtureOptions {
  capabilities?: Record<string, unknown>;
  serverInfo?: Record<string, unknown>;
}

export function mcpReply(
  id: McpRpc["id"],
  result: unknown,
  headers: Record<string, string> = {},
): Response {
  return Response.json({ jsonrpc: "2.0", id, result }, { headers });
}

export function mcpStream(chunks: (send: (message: unknown) => void) => Promise<void>): Response {
  const encoder = new TextEncoder();
  return new Response(
    new ReadableStream({
      async start(controller) {
        await chunks((message) =>
          controller.enqueue(encoder.encode(`data: ${JSON.stringify(message)}\n\n`)),
        );
        controller.close();
      },
    }),
    { headers: { "content-type": "text/event-stream" } },
  );
}

/** `answer` returns a result, a whole response, or nothing for an unknown method. */
export function mcpHttpServer(
  answer: (message: McpRpc, request: Request) => unknown,
  options: McpFixtureOptions = {},
) {
  return Bun.serve({
    port: 0,
    async fetch(request) {
      if (request.method !== "POST") return new Response(null, { status: 405 });
      const message = (await request.json()) as McpRpc;
      const answered = await answer(message, request);
      if (answered instanceof Response) return answered;
      if (answered !== undefined) return mcpReply(message.id, answered);
      if (message.id === undefined) return new Response(null, { status: 202 });
      if (message.method === "initialize")
        return mcpReply(message.id, {
          protocolVersion: "2025-06-18",
          capabilities: options.capabilities ?? { tools: {} },
          serverInfo: options.serverInfo ?? { name: "fixture", version: "1.0.0" },
        });
      return Response.json({
        jsonrpc: "2.0",
        id: message.id,
        error: { code: -32601, message: "Method not found" },
      });
    },
  });
}
