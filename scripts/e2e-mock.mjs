import { conversationReply } from "../tests/helpers/conversation-provider.mjs";
import { freshLookReply } from "../tests/helpers/fresh-look-provider.mjs";
import { skillReply } from "../tests/helpers/skill-provider.mjs";
import { subagentReply } from "../tests/helpers/subagent-provider.mjs";

const port = Number(process.env.E2E_MOCK_PORT ?? 0);
const delayMs = Math.max(0, Number(process.env.E2E_MOCK_DELAY_MS ?? 0));
const chunkMs = Math.max(0, Number(process.env.E2E_MOCK_CHUNK_MS ?? 0));
const summaryPauseMs = Math.max(0, Number(process.env.E2E_MOCK_SUMMARY_PAUSE_MS ?? 0));
const holdSummary = process.env.E2E_MOCK_HOLD_SUMMARY === "1";
const twinLearning = process.env.E2E_MOCK_TWIN_LEARNING === "1";
const requests = process.env.E2E_MOCK_RECORD_REQUESTS === "1" ? [] : undefined;
let releaseSummary;
const summaryReleased = new Promise((resolve) => {
  releaseSummary = resolve;
});
/** Final answer for previews (scripts/ui-preview.mjs `mockEnv`); without it, the README summary. */
const replyOverride = process.env.E2E_MOCK_REPLY;
let twinResponseOverride = replyOverride;
let twinRequests = 0;
const usage = process.env.E2E_MOCK_USAGE ? JSON.parse(process.env.E2E_MOCK_USAGE) : undefined;
/** First-turn tool calls for previews, JSON `[{"name":"read","arguments":{"path":"a.ts"}}]`. */
const firstCalls =
  process.env.E2E_MOCK_CALLS === undefined
    ? [{ id: "call_read_readme", name: "read", arguments: { path: "README.md" } }]
    : JSON.parse(process.env.E2E_MOCK_CALLS);

function chunk(payload) {
  return `data: ${JSON.stringify(payload)}\n\n`;
}

function event(delta, finishReason = null) {
  return chunk({
    id: "chatcmpl-e2e-mock",
    object: "chat.completion.chunk",
    created: Math.floor(Date.now() / 1000),
    model: "e2e-model",
    choices: [{ index: 0, delta, finish_reason: finishReason }],
  });
}

function sse(body) {
  return new Response(body, {
    headers: {
      "content-type": "text/event-stream",
      "cache-control": "no-cache",
      connection: "keep-alive",
    },
  });
}

function hasToolResult(messages) {
  return Array.isArray(messages) && messages.some((message) => message?.role === "tool");
}

const summaryParts = [
  "Вот итог проверки.\n\n",
  "| Проверка | Результат |\n| --- | --- |\n| README найден | да |\n| Ошибок нет | да |\n\n",
  "<summary>\n",
  "<h2>README прочитан</h2>",
  "<p>Файл открыт и проверен. Ниже короткая сводка.</p>",
  "<table><thead><tr><th>Пункт</th><th>Значение</th></tr></thead><tbody>",
  "<tr><td>Файл</td><td><code>README.md</code></td></tr>",
  "<tr><td>Статус</td><td>готово</td></tr>",
  "</tbody></table>",
  '<div data-tabs><div role="tablist">',
  '<button type="button" role="tab" aria-selected="true" data-tab-target="panel-1">Первый</button>',
  '<button type="button" role="tab" aria-selected="false" data-tab-target="panel-2">Второй</button>',
  "</div>",
  '<section role="tabpanel" id="panel-1">Первый раздел</section>',
  '<section role="tabpanel" id="panel-2" hidden>Второй раздел</section>',
  "</div>",
  '<p id="summary-probe">JS не запущен</p>',
  '<script>document.getElementById("summary-probe").textContent = "JS работает";</script>',
  "</summary>",
];

const server = Bun.serve({
  port,
  async fetch(request) {
    const url = new URL(request.url);
    if (url.pathname === "/health") return new Response("ok");
    if (requests && url.pathname === "/control/requests") return Response.json(requests);
    if (twinLearning && url.pathname === "/control/twin") {
      if (request.method === "POST") {
        const value = await request.json();
        twinResponseOverride = value.response;
      }
      return Response.json({ requests: twinRequests });
    }
    if (request.method === "POST" && url.pathname === "/control/summary/continue") {
      releaseSummary();
      return new Response("ok");
    }
    if (request.method === "POST" && url.pathname === "/v1/audio/transcriptions") {
      const form = await request.formData();
      const file = form.get("file");
      if (!(file instanceof File) || file.size === 0)
        return new Response("missing audio", { status: 400 });
      await Bun.sleep(700);
      return Response.json({ text: "Добавь голосовой ввод." });
    }
    if (request.method !== "POST" || !url.pathname.endsWith("/chat/completions")) {
      return new Response("not found", { status: 404 });
    }
    // Explicitly held fixtures advance only when the test releases them.
    if (holdSummary || twinLearning) server.timeout(request, 0);

    const body = await request.json();
    if (requests && requests.length < 32) requests.push(body.messages);
    if (body.model === "eyes")
      return sse(
        `${event({ content: "A screenshot with a small test image." }, "stop")}data: [DONE]\n\n`,
      );
    const system = body.messages?.find((message) => message?.role === "system")?.content ?? "";
    const skillAnswer = skillReply(system);
    if (skillAnswer) {
      await Bun.sleep(400);
      return sse(`${event({ content: JSON.stringify(skillAnswer) }, "stop")}data: [DONE]\n\n`);
    }
    if (delayMs > 0) await Bun.sleep(delayMs);
    const isTwinPrompt = typeof system === "string" && system.startsWith("# Twin:");
    if ((twinLearning && (!body.tools || body.tools.length === 0)) || isTwinPrompt) {
      if (twinLearning) {
        twinRequests += 1;
        await summaryReleased;
      }
      if (system.startsWith("# Twin: consult")) {
        const data = body.messages.at(-1)?.content ?? "";
        const profile = JSON.parse(
          data.split("## Confirmed profile")[1].split("```text\n")[1].split("\n```")[0],
        );
        return sse(
          `${event({ content: `\`\`\`json\n${JSON.stringify({ answer: profile[0]?.content ?? "Unknown preference", abstained: !profile.length, entryIds: profile.slice(0, 1).map((entry) => entry.id) })}\n\`\`\`` }, "stop")}data: [DONE]\n\n`,
        );
      }
      if (system.startsWith("# Twin: represent") || system.startsWith("# Twin: act as the user")) {
        return sse(
          `${event({ content: twinResponseOverride?.includes('"verdict"') ? twinResponseOverride : JSON.stringify({ verdict: "pass", voice: "Ок.", instructions: "", entryIds: [], emotion: "calm" }) }, "stop")}data: [DONE]\n\n`,
        );
      }
      if (twinResponseOverride === "invalid JSON") {
        return sse(`${event({ content: "invalid JSON" }, "stop")}data: [DONE]\n\n`);
      }
      return sse(
        `${event({ content: twinResponseOverride?.includes('"candidates"') ? twinResponseOverride : JSON.stringify({ candidates: [] }) }, "stop")}data: [DONE]\n\n`,
      );
    }
    const opinion = freshLookReply(body);
    if (opinion) return sse(`${event({ content: opinion }, "stop")}data: [DONE]\n\n`);
    if (replyOverride !== undefined && firstCalls.length === 0)
      return sse(`${event({ content: replyOverride }, "stop")}data: [DONE]\n\n`);
    const conversation =
      (await subagentReply(
        body,
        firstCalls.some((call) => call.name === "task"),
        holdSummary ? summaryReleased : Promise.resolve(),
      )) ?? (await conversationReply(body));
    if (conversation) {
      if (
        holdSummary &&
        !conversation.calls &&
        body.tools?.some((tool) => tool.function?.name === "worker")
      ) {
        return sse(
          new ReadableStream({
            async start(controller) {
              const encode = new TextEncoder();
              controller.enqueue(encode.encode(event({ content: conversation.text })));
              await summaryReleased;
              controller.enqueue(encode.encode(`${event({}, "stop")}data: [DONE]\n\n`));
              controller.close();
            },
          }),
        );
      }
      const delta = conversation.calls
        ? {
            ...(conversation.text ? { content: conversation.text } : {}),
            tool_calls: conversation.calls.map((call, index) => ({
              index,
              id: call.id,
              type: "function",
              function: { name: call.name, arguments: JSON.stringify(call.arguments) },
            })),
          }
        : { content: conversation.text };
      return sse(`${event(delta, conversation.calls ? "tool_calls" : "stop")}data: [DONE]\n\n`);
    }

    const results = (body.messages ?? []).filter((message) => message?.role === "tool").length;
    // A call with `after` waits for that many tool results, like a tool that has to load first.
    const calls = firstCalls.filter((call) => (call.after ?? 0) === results);
    if (!hasToolResult(body.messages) || calls.length) {
      return sse(
        [
          event({ role: "assistant", content: "Проверяю README. " }),
          event(
            {
              tool_calls: calls.map((call, index) => ({
                index,
                id: call.id ?? `call_preview_${results + index}`,
                type: "function",
                function: { name: call.name, arguments: JSON.stringify(call.arguments) },
              })),
            },
            "tool_calls",
          ),
          // Configured usage belongs to the final response; earlier fixture turns report zero.
          ...(usage
            ? [chunk({ choices: [], usage: { prompt_tokens: 0, completion_tokens: 0 } })]
            : []),
          "data: [DONE]\n\n",
        ].join(""),
      );
    }

    const finalEvents = [
      { body: event({ role: "assistant", content: "Файл прочитан. " }), part: "" },
      ...(replyOverride === undefined ? summaryParts : [replyOverride]).map((part, index) => ({
        body: event({ content: part }),
        part,
        pauseSummary: replyOverride === undefined && index === 2,
      })),
      { body: event({}, "stop"), part: "" },
      ...(usage
        ? [
            {
              body: chunk({
                usage: {
                  prompt_tokens: usage.input,
                  completion_tokens: usage.output,
                  prompt_tokens_details: { cached_tokens: usage.cached },
                  completion_tokens_details: { reasoning_tokens: usage.reasoning },
                },
              }),
              part: "",
            },
          ]
        : []),
      { body: "data: [DONE]\n\n", part: "" },
    ];

    if (chunkMs > 0 || summaryPauseMs > 0 || holdSummary) {
      const stream = new ReadableStream({
        async start(controller) {
          const encoder = new TextEncoder();
          try {
            for (const item of finalEvents) {
              controller.enqueue(encoder.encode(item.body));
              if (holdSummary && item.pauseSummary) await summaryReleased;
              const wait = item.pauseSummary ? summaryPauseMs : chunkMs;
              if (wait > 0) await Bun.sleep(wait);
            }
          } finally {
            controller.close();
          }
        },
      });
      return new Response(stream, {
        headers: {
          "content-type": "text/event-stream",
          "cache-control": "no-cache",
          connection: "keep-alive",
        },
      });
    }

    return sse(finalEvents.map((item) => item.body).join(""));
  },
});

console.error(`e2e mock provider on http://127.0.0.1:${server.port}/v1`);
console.log(JSON.stringify({ port: server.port }));
