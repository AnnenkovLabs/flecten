import { expect, test } from "bun:test";
import { parseMcpServerConfig } from "../../src/mcp/config";
import { connectMcpServers } from "../../src/mcp/session";
import { mcpHttpServer, mcpStream } from "../fixtures/mcp-http-server";

test("reads paged resources and prompts and reacts to list_changed", async () => {
  let added = false;
  const server = mcpHttpServer(
    (message) => {
      const cursor = message.params?.cursor;
      switch (message.method) {
        case "tools/list":
          return { tools: [] };
        case "resources/list":
          return cursor === undefined
            ? {
                resources: [{ uri: "file:///a", name: "A", mimeType: "text/plain" }],
                nextCursor: "page-2",
              }
            : {
                resources: [
                  { uri: "file:///b", name: "B" },
                  ...(added ? [{ uri: "file:///c", name: "C" }] : []),
                ],
              };
        case "resources/templates/list":
          return { resourceTemplates: [{ uriTemplate: "file:///{path}", name: "file" }] };
        case "resources/read": {
          const uri = message.params?.uri;
          if (uri === "file:///blob")
            return {
              contents: [{ uri, mimeType: "application/octet-stream", blob: "aGVsbG8=" }],
            };
          added = true;
          return mcpStream(async (send) => {
            send({ jsonrpc: "2.0", method: "notifications/resources/list_changed" });
            send({
              jsonrpc: "2.0",
              id: message.id,
              result: { contents: [{ uri, mimeType: "text/plain", text: "hello" }] },
            });
          });
        }
        case "prompts/list":
          return cursor === undefined
            ? {
                prompts: [{ name: "greet", arguments: [{ name: "name", required: true }] }],
                nextCursor: "prompts-2",
              }
            : { prompts: [{ name: "summarize" }] };
        case "prompts/get":
          return {
            description: "Greeting prompt",
            messages: [
              {
                role: "assistant",
                content: {
                  type: "resource",
                  resource: { uri: "file:///a", text: "resource text" },
                },
              },
            ],
          };
        default:
          return undefined;
      }
    },
    { capabilities: { tools: {}, resources: { listChanged: true }, prompts: {} } },
  );
  const runtime = await connectMcpServers(
    { docs: parseMcpServerConfig({ url: server.url.href }) },
    ".",
  );
  try {
    const catalog = runtime.catalogs?.[0];
    if (!catalog) throw new Error("catalogs were not exposed");
    expect(catalog.resourceItems.map((item) => item.uri)).toEqual(["file:///a", "file:///b"]);
    expect(catalog.resourceTemplates.map((item) => item.uriTemplate)).toEqual(["file:///{path}"]);
    expect(catalog.promptItems.map((item) => item.name)).toEqual(["greet", "summarize"]);
    expect(await catalog.resources.readResource("file:///blob")).toEqual([
      { kind: "blob", uri: "file:///blob", mimeType: "application/octet-stream", blob: "aGVsbG8=" },
    ]);
    const prompt = await catalog.prompts.getPrompt("greet", { name: "Sasha" });
    expect(prompt.messages[0]?.content).toEqual({
      type: "resource",
      resource: { kind: "text", uri: "file:///a", text: "resource text" },
    });

    expect(await catalog.resources.readResource("file:///a")).toEqual([
      { kind: "text", uri: "file:///a", mimeType: "text/plain", text: "hello" },
    ]);
    while ((runtime.catalogs?.[0]?.resourceItems.length ?? 0) < 3) await Bun.sleep(5);
    expect(runtime.statuses[0]?.resources).toBe(3);
  } finally {
    await runtime.close();
    server.stop(true);
  }
});
