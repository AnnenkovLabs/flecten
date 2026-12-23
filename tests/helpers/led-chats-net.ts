import { connect, createServer, type Socket } from "node:net";

// The network of the led chats tests: one fake model for both computers and a proxy that can drop.

export const LEAD = "lead-model";
export const LED = "led-model";
const WAKE = "Flecten has news from chats you lead.";

export const closers: (() => unknown)[] = [];

interface Request {
  model: string;
  messages: Array<{ role: string; content?: unknown }>;
}
type Reply = string | { tool: string; args: unknown };

export const textOf = (value: unknown) => JSON.stringify(value);

function sse(reply: Reply): Response {
  const chunk = (delta: unknown, finish: string) =>
    `data: ${JSON.stringify({ choices: [{ delta, finish_reason: finish }] })}\n\n`;
  const body =
    typeof reply === "string"
      ? chunk({ content: reply }, "stop")
      : chunk(
          {
            tool_calls: [
              {
                index: 0,
                id: `call_${crypto.randomUUID()}`,
                type: "function",
                function: { name: reply.tool, arguments: JSON.stringify(reply.args) },
              },
            ],
          },
          "tool_calls",
        );
  return new Response(`${body}data: [DONE]\n\n`, {
    headers: { "content-type": "text/event-stream" },
  });
}

/**
 * One model for both computers. The leader calls `chats` with the JSON after `CALL ` in its last
 * prompt; a led chat does what its brief names.
 */
export function fakeModel() {
  const requests: Request[] = [];
  const gate = Promise.withResolvers<void>();
  const answered = (request: Request, at: number) =>
    request.messages.slice(at).some((message) => message.role === "tool");
  const server = Bun.serve({
    port: 0,
    idleTimeout: 0,
    async fetch(incoming) {
      const request = (await incoming.json()) as Request;
      requests.push(request);
      // Flecten adds notices of its own as user messages: the one that asks for something counts.
      const at = request.messages.findLastIndex((message) => {
        const text = textOf(message);
        return message.role === "user" && (text.includes("CALL ") || text.includes(WAKE));
      });
      const prompt = textOf(request.messages[at]);
      if (request.model === LED) {
        const all = textOf(request.messages);
        const at = request.messages.findIndex((message) => textOf(message).includes("BRIEF:"));
        if (all.includes("BRIEF:copy"))
          return sse(
            answered(request, at)
              ? "Copied."
              : { tool: "bash", args: { command: "cat note.txt > seen.txt" } },
          );
        if (all.includes("BRIEF:ask"))
          return sse(
            answered(request, at)
              ? `Answered: ${textOf(request.messages.findLast((message) => message.role === "tool"))}`
              : {
                  tool: "ask",
                  args: { questions: [{ id: "c", header: "Colour", question: "Which colour?" }] },
                },
          );
        if (all.includes("BRIEF:wait")) await gate.promise;
        return sse("Finished the long task.");
      }
      if (prompt.includes(WAKE)) return sse("Noted.");
      if (at < 0 || answered(request, at)) return sse("Done.");
      const text = String(request.messages[at]?.content);
      const json = text.slice(text.indexOf("CALL ") + 5, text.lastIndexOf("}") + 1);
      return sse({ tool: "chats", args: JSON.parse(json) });
    },
  });
  closers.push(() => server.stop(true));
  return {
    url: `http://127.0.0.1:${server.port}/v1`,
    requests,
    release: () => gate.resolve(),
    /** Each news a leader was woken with, once however many model calls its run took. */
    wakes: () => [
      ...new Set(
        requests
          .filter((r) => r.model === LEAD)
          .flatMap((r) => r.messages.filter((m) => m.role === "user" && textOf(m).includes(WAKE)))
          .map((m) => String(m.content)),
      ),
    ],
  };
}

export async function tcpProxy(target: number) {
  const sockets = new Set<Socket>();
  let cut = false;
  const server = createServer((from) => {
    if (cut) return void from.destroy();
    const to = connect(target, "127.0.0.1");
    for (const [socket, other] of [
      [from, to],
      [to, from],
    ] as const) {
      sockets.add(socket);
      socket.pipe(other);
      socket.on("error", () => undefined);
      socket.on("close", () => {
        sockets.delete(socket);
        other.destroy();
      });
    }
  });
  await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
  const address = server.address();
  if (!address || typeof address === "string") throw new Error("no proxy port");
  const proxy = {
    url: `http://127.0.0.1:${address.port}`,
    down() {
      cut = true;
      for (const socket of sockets) socket.destroy();
    },
    up() {
      cut = false;
    },
  };
  closers.push(() => {
    proxy.down();
    server.close();
  });
  return proxy;
}
