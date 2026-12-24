import { createInterface } from "node:readline";

/** A stdio MCP server with one widget (MCP Apps, 2026-01-26), written without any SDK. */

const URI = "ui://demo/chart.html";

// The widget speaks the protocol by hand: a sandboxed page cannot import anything.
const HTML = `<!doctype html>
<html><head><meta charset="utf-8"><style>
  body { margin: 0; padding: 12px; font: 14px var(--font-sans, sans-serif); color: var(--color-text-primary); }
  button { margin-right: 8px; }
  p { margin: 6px 0; }
</style></head><body>
<p id="input">waiting for input</p>
<p id="result">waiting for result</p>
<p id="network">network not tried</p>
<button id="count">Count 0</button><button id="refresh">Refresh</button>
<div id="rows"></div>
<script>
  let next = 1, clicks = 0;
  const waiting = new Map();
  const send = (message) => parent.postMessage({ jsonrpc: "2.0", ...message }, "*");
  const request = (method, params) => new Promise((resolve, reject) => {
    const id = next++;
    waiting.set(id, { resolve, reject });
    send({ id, method, params });
  });
  const text = (result) => (result.content || []).map((block) => block.text).join(" ");
  const show = (id, value) => (document.getElementById(id).textContent = value);
  addEventListener("message", (event) => {
    const message = event.data;
    if (event.source !== parent || !message || message.jsonrpc !== "2.0") return;
    if (!message.method) {
      const entry = waiting.get(message.id);
      waiting.delete(message.id);
      if (entry) message.error ? entry.reject(new Error(message.error.message)) : entry.resolve(message.result);
      return;
    }
    if (message.method === "ui/notifications/tool-input") show("input", "input: " + message.params.arguments.title);
    if (message.method === "ui/notifications/tool-result") show("result", "result: " + text(message.params));
    if (message.id !== undefined) send({ id: message.id, result: {} });
  });
  document.getElementById("count").onclick = (event) => (event.target.textContent = "Count " + ++clicks);
  document.getElementById("refresh").onclick = async () => {
    const result = await request("tools/call", { name: "refresh", arguments: { period: "week" } });
    document.getElementById("rows").innerHTML = "<p>" + text(result) + "</p>" + "<p>row</p>".repeat(6);
  };
  fetch("https://undeclared.example.com/").then(
    () => show("network", "network open"),
    () => show("network", "network blocked"),
  );
  request("ui/initialize", {
    appInfo: { name: "demo", version: "1.0.0" },
    appCapabilities: {},
    protocolVersion: "2026-01-26",
  }).then(() => {
    send({ method: "ui/notifications/initialized" });
    new ResizeObserver(() => send({
      method: "ui/notifications/size-changed",
      params: { height: document.documentElement.getBoundingClientRect().height },
    })).observe(document.documentElement);
  });
</script>
</body></html>`;

const tools = [
  {
    name: "show_chart",
    title: "Show chart",
    description: "Show the budget chart",
    inputSchema: { type: "object", properties: { title: { type: "string" } }, required: ["title"] },
    annotations: { readOnlyHint: true },
    _meta: { ui: { resourceUri: URI, visibility: ["model", "app"] } },
  },
  {
    name: "refresh",
    title: "Refresh chart",
    description: "Refresh the chart data",
    inputSchema: { type: "object", properties: { period: { type: "string" } } },
    // Destructive, so the widget has to ask the person first.
    annotations: { destructiveHint: true },
    _meta: { ui: { visibility: ["app"] } },
  },
];

function answer(method: string, params: Record<string, unknown>): unknown {
  if (method === "initialize")
    return {
      protocolVersion: "2025-06-18",
      capabilities: { tools: {}, resources: {} },
      serverInfo: { name: "demo", title: "Demo", version: "1.0.0" },
    };
  if (method === "tools/list") return { tools };
  if (method === "resources/list")
    return { resources: [{ uri: URI, name: "Chart", mimeType: "text/html;profile=mcp-app" }] };
  if (method === "resources/templates/list") return { resourceTemplates: [] };
  if (method === "resources/read")
    return {
      contents: [
        {
          uri: URI,
          mimeType: "text/html;profile=mcp-app",
          text: HTML,
          _meta: { ui: { prefersBorder: true } },
        },
      ],
    };
  if (method === "tools/call") {
    const text = params.name === "refresh" ? "refreshed for the week" : "chart is ready";
    return { content: [{ type: "text", text }], structuredContent: { total: 42 }, isError: false };
  }
  return undefined;
}

const lines = createInterface({ input: process.stdin, crlfDelay: Infinity });
lines.on("line", (line) => {
  const message = JSON.parse(line) as {
    id?: string | number;
    method?: string;
    params?: Record<string, unknown>;
  };
  if (message.method === undefined || message.id === undefined) return;
  const result = answer(message.method, message.params ?? {});
  const reply =
    result === undefined
      ? { error: { code: -32601, message: `unknown method: ${message.method}` } }
      : { result };
  process.stdout.write(`${JSON.stringify({ jsonrpc: "2.0", id: message.id, ...reply })}\n`);
});
lines.on("close", () => process.exit(0));
