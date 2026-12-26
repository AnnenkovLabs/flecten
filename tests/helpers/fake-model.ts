// A scripted model that speaks the four wire protocols over streaming HTTP.

export interface Step {
  text?: string;
  think?: string;
  /** Tool calls: [name, arguments]. A string is sent as it is, to script broken JSON. */
  calls?: [string, unknown][];
  /** Answer with this HTTP status instead of a stream. */
  status?: number;
  error?: string;
  /** Cut the stream after the first chunk. */
  broken?: boolean;
  /** Send the first chunk and then nothing until the client leaves. */
  hang?: boolean;
  delayMs?: number;
  /** The number in the ids of its calls, where the order of requests is chance. */
  n?: number;
  usage?: [number, number];
}

export interface Seen {
  path: string;
  body: Record<string, unknown>;
}

export interface FakeModel {
  url: string;
  requests: Seen[];
  script: Step[];
  /** Answers requests that carry no tools: titles, small tasks, summaries. */
  side: (seen: Seen) => Step;
  /** Answers a request before the script does, for models of several sessions at once. */
  route?: (seen: Seen) => Step | undefined;
  /** Plain HTTP pages for web tools, by path. */
  pages: Map<string, { body: string; type: string }>;
  stop(): void;
}

const data = (value: unknown, event?: string) =>
  `${event ? `event: ${event}\n` : ""}data: ${JSON.stringify(value)}\n\n`;
const json = (args: unknown) => (typeof args === "string" ? args : JSON.stringify(args));

function openaiChat(step: Step, n: number): string[] {
  const [input, output] = step.usage ?? [100, 20];
  const chunk = (delta: unknown, finish: string | null = null) =>
    data({ choices: [{ index: 0, delta, finish_reason: finish }] });
  return [
    ...(step.think ? [chunk({ reasoning_content: step.think })] : []),
    ...(step.text ? [chunk({ content: step.text })] : []),
    ...(step.calls ?? []).map(([name, args], index) =>
      chunk({
        tool_calls: [
          {
            index,
            id: `call_${n}_${index}`,
            type: "function",
            function: { name, arguments: json(args) },
          },
        ],
      }),
    ),
    data({
      choices: [{ index: 0, delta: {}, finish_reason: step.calls ? "tool_calls" : "stop" }],
      usage: { prompt_tokens: input, completion_tokens: output, total_tokens: input + output },
    }),
    "data: [DONE]\n\n",
  ];
}

function openaiResponses(step: Step, n: number): string[] {
  const [input, output] = step.usage ?? [100, 20];
  const out: string[] = [];
  const items: unknown[] = [];
  const add = (value: { type: string } & Record<string, unknown>) =>
    out.push(data(value, value.type));
  if (step.think) {
    add({ type: "response.reasoning_summary_text.delta", output_index: 0, delta: step.think });
  }
  if (step.text) {
    const item = {
      type: "message",
      id: `msg_${n}`,
      role: "assistant",
      content: [{ type: "output_text", text: step.text }],
    };
    add({ type: "response.output_text.delta", output_index: items.length, delta: step.text });
    add({ type: "response.output_item.done", output_index: items.length, item });
    items.push(item);
  }
  for (const [index, [name, args]] of (step.calls ?? []).entries()) {
    const item = {
      type: "function_call",
      id: `fc_${n}_${index}`,
      call_id: `call_${n}_${index}`,
      name,
      arguments: json(args),
    };
    const at = items.length;
    add({ type: "response.output_item.added", output_index: at, item: { ...item, arguments: "" } });
    add({
      type: "response.function_call_arguments.delta",
      output_index: at,
      item_id: item.id,
      delta: item.arguments,
    });
    add({
      type: "response.function_call_arguments.done",
      output_index: at,
      item_id: item.id,
      arguments: item.arguments,
    });
    add({ type: "response.output_item.done", output_index: at, item });
    items.push(item);
  }
  add({
    type: "response.completed",
    response: {
      id: `resp_${n}`,
      status: "completed",
      output: items,
      usage: { input_tokens: input, output_tokens: output, total_tokens: input + output },
    },
  });
  return out;
}

function anthropic(step: Step, n: number): string[] {
  const [input, output] = step.usage ?? [100, 20];
  const out: string[] = [];
  const add = (value: { type: string } & Record<string, unknown>) =>
    out.push(data(value, value.type));
  add({
    type: "message_start",
    message: {
      id: `msg_${n}`,
      role: "assistant",
      usage: { input_tokens: input, output_tokens: 0 },
    },
  });
  let index = 0;
  const block = (start: unknown, ...deltas: unknown[]) => {
    add({ type: "content_block_start", index, content_block: start });
    for (const delta of deltas) add({ type: "content_block_delta", index, delta });
    add({ type: "content_block_stop", index });
    index += 1;
  };
  if (step.think)
    block(
      { type: "thinking", thinking: "" },
      { type: "thinking_delta", thinking: step.think },
      { type: "signature_delta", signature: "signed" },
    );
  if (step.text) block({ type: "text", text: "" }, { type: "text_delta", text: step.text });
  for (const [i, [name, args]] of (step.calls ?? []).entries())
    block(
      { type: "tool_use", id: `toolu_${n}_${i}`, name, input: {} },
      { type: "input_json_delta", partial_json: json(args) },
    );
  add({
    type: "message_delta",
    delta: { stop_reason: step.calls ? "tool_use" : "end_turn" },
    usage: { output_tokens: output },
  });
  add({ type: "message_stop" });
  return out;
}

function gemini(step: Step, n: number): string[] {
  const [input, output] = step.usage ?? [100, 20];
  const parts: unknown[] = [
    ...(step.think ? [{ text: step.think, thought: true }] : []),
    ...(step.text ? [{ text: step.text }] : []),
    ...(step.calls ?? []).map(([name, args], i) => ({
      functionCall: { id: `call_${n}_${i}`, name, args: typeof args === "string" ? args : args },
    })),
  ];
  return [
    ...parts.map((part) => data({ candidates: [{ content: { role: "model", parts: [part] } }] })),
    data({
      candidates: [{ content: { role: "model", parts: [] }, finishReason: "STOP" }],
      usageMetadata: {
        promptTokenCount: input,
        candidatesTokenCount: output,
        totalTokenCount: input + output,
      },
    }),
  ];
}

function hasTools(body: Record<string, unknown>): boolean {
  return Array.isArray(body.tools) && body.tools.length > 0;
}

export function fakeModel(): FakeModel {
  let served = 0;
  const server = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    idleTimeout: 0,
    async fetch(request) {
      const url = new URL(request.url);
      if (request.method === "GET") {
        const page = model.pages.get(url.pathname);
        return page
          ? new Response(page.body, { headers: { "content-type": page.type } })
          : new Response("not found", { status: 404 });
      }
      const body = (await request.json().catch(() => ({}))) as Record<string, unknown>;
      const seen = { path: url.pathname + url.search, body };
      model.requests.push(seen);
      const step: Step =
        model.route?.(seen) ??
        (hasTools(body)
          ? (model.script.shift() ?? { text: "<summary>Script is over.</summary>" })
          : model.side(seen));
      served += 1;
      if (step.delayMs) await Bun.sleep(step.delayMs);
      if (step.status)
        return Response.json(
          { error: { message: step.error ?? `scripted ${step.status}`, type: "scripted" } },
          { status: step.status, headers: step.status === 429 ? { "retry-after": "0" } : {} },
        );
      const encode = url.pathname.endsWith("/chat/completions")
        ? openaiChat
        : url.pathname.endsWith("/responses")
          ? openaiResponses
          : url.pathname.endsWith("/messages")
            ? anthropic
            : gemini;
      const chunks = encode(step, step.n ?? served);
      const headers = { "content-type": "text/event-stream" };
      if (!step.broken && !step.hang) return new Response(chunks.join(""), { headers });
      return new Response(
        new ReadableStream({
          async start(controller) {
            controller.enqueue(new TextEncoder().encode(chunks[0]));
            if (step.broken) {
              await Bun.sleep(20);
              controller.close();
            }
          },
        }),
        { headers },
      );
    },
  });
  const model: FakeModel = {
    url: `http://127.0.0.1:${server.port}`,
    requests: [],
    script: [],
    side: () => ({ text: "Parity title" }),
    pages: new Map(),
    stop: () => server.stop(true),
  };
  return model;
}
