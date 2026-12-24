import { expect, test } from "bun:test";
import { connectorTools } from "../../src/app/agent/connector";
import { AgentHost } from "../../src/app/agent/host";
import { strictSchema } from "../../src/providers/schema";
import type { ToolContext } from "../../src/tools/types";

test("connector text shows the state and what to do without addresses, headers or tokens", async () => {
  const host = new AgentHost();
  host.attach({
    broadcast: () => {},
    command: async () => ({
      mcp: {
        servers: [
          {
            id: "tracker",
            enabled: true,
            state: "failed",
            target: "https://mcp.example/?key=url-secret",
            tools: [],
            problem: {
              kind: "sign_in",
              detail:
                "401 for request with Authorization: Bearer topsecretvalue123456\nsk-abcdefgh12345678\nCookie: session=hidden-cookie",
            },
          },
        ],
        authorizations: [],
        catalogs: [],
      },
    }),
  });
  const tools = connectorTools(host);
  for (const tool of tools) expect(strictSchema(tool.parameters).strict).toBe(true);
  const status = tools.find((tool) => tool.name === "connector_status");
  const context = { signal: new AbortController().signal } as ToolContext;
  const output = (await status?.execute({}, context))?.output ?? "";
  expect(output).toContain("state: failed");
  expect(output).toContain("connector_sign_in");
  for (const secret of ["topsecretvalue123456", "abcdefgh12345678", "hidden-cookie", "url-secret"])
    expect(output).not.toContain(secret);
});
