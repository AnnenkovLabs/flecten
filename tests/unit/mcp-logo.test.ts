import { expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { siteIcon } from "../../src/mcp/icon";
import { detectMcp } from "../../src/mcp/setup/detect";
import { popularDrafts } from "../../src/mcp/setup/popular";
import { registryDrafts } from "../../src/mcp/setup/registry";
import { serverLogo } from "../../ui/src/lib/mcp/logo";
import { MCP_LOGOS } from "../../ui/src/lib/mcp/logos.generated";

test("every popular server has a logo, and every logo has its file", () => {
  const without = popularDrafts().filter(
    ({ id, server }) => !serverLogo({ id, address: server.kind === "remote" ? server.url : "" }),
  );
  expect(without.map((draft) => draft.id)).toEqual([]);
  for (const file of MCP_LOGOS.values()) expect(existsSync(`ui/public/${file}`)).toBe(true);
});

test("a stranger's address does not get the logo its name asks for", () => {
  expect(serverLogo({ id: "github", address: "https://mcp.evil.example/mcp" })).toBeUndefined();
  expect(serverLogo({ id: "github", address: "https://github.com.evil.example" })).toBeUndefined();
  expect(serverLogo({ id: "x", address: "https://mcp.linear.app/mcp" })).toMatchObject({
    file: "mcp-logos/linear.svg",
  });
  expect(serverLogo({ id: "github-mcp-server", address: "npx -y pkg" })).toMatchObject({
    file: "mcp-logos/github.svg",
  });
});

test("a server without a picture falls back to its publisher or its site", () => {
  const entry = (name: string) =>
    registryDrafts({
      name,
      remotes: [{ type: "streamable-http", url: "https://a.example/mcp" }],
    })[0];
  expect(entry("io.github.octo/a")?.iconSource).toBe(
    "https://avatars.githubusercontent.com/octo?s=80",
  );
  expect(entry("com.example/a")?.iconSource).toBe("https://example.com/favicon.ico");
  expect(siteIcon("https://mcp.example.com/mcp")).toBe("https://example.com/favicon.ico");
  expect(siteIcon("http://localhost:3000/mcp")).toBeUndefined();
});

test("a pasted server of ours is introduced by its proper name, a renamed one keeps its name", async () => {
  const config = (name: string) =>
    JSON.stringify({ mcpServers: { [name]: { url: "https://mcp.linear.app/mcp" } } });
  expect((await detectMcp(config("linear")))[0]).toMatchObject({
    name: "Linear",
    description: "Issues, projects and cycles",
  });
  expect((await detectMcp(config("work")))[0]?.name).toBe("work");
});
