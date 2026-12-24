import { expect, test } from "bun:test";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { foundServers } from "../../src/mcp/setup/found";

test("foundServers reads Claude, Codex and VS Code files of one computer", async () => {
  const home = await mkdtemp(join(tmpdir(), "mcp-found-"));
  const cwd = join(home, "project");
  const write = async (path: string, text: string) => {
    await mkdir(dirname(path), { recursive: true });
    await writeFile(path, text);
  };
  const appData = {
    win32: join(home, "AppData", "Roaming"),
    darwin: join(home, "Library", "Application Support"),
  } as Partial<Record<NodeJS.Platform, string>>;
  const roaming = process.env.APPDATA;
  if (process.platform === "win32") process.env.APPDATA = appData.win32;
  process.env.MCP_SET_VARIABLE = "s3cret";
  try {
    await write(
      join(home, ".claude.json"),
      JSON.stringify({
        mcpServers: {
          linear: { type: "http", url: "https://mcp.linear.app/mcp" },
          off: { command: "npx", disabled: true },
        },
        projects: { [cwd]: { mcpServers: { local: { command: "npx", args: ["-y", "a"] } } } },
      }),
    );
    await write(
      join(cwd, ".mcp.json"),
      '{"mcpServers":{"linear":{"url":"https://other.example"}}}',
    );
    const reference = (id: string) =>
      JSON.stringify({ mcpServers: { [id]: { command: "x", env: { K: "${MCP_SET_VARIABLE}" } } } });
    await write(join(home, ".gemini", "settings.json"), reference("own"));
    await write(join(cwd, ".cursor", "mcp.json"), reference("repo"));
    await write(
      join(home, ".codex", "config.toml"),
      '[mcp_servers.db]\ncommand = "uvx"\nargs = ["db"]\nenv = { KEY = "s3" }\n\n[mcp_servers.no]\ncommand = "x"\nenabled = false\n',
    );
    await write(
      join(appData[process.platform] ?? join(home, ".config"), "Code", "User", "mcp.json"),
      '// user\n{"servers":{"gh":{"url":"https://api.githubcopilot.com/mcp/",},},}',
    );
    await write(join(home, ".cursor", "mcp.json"), "not json");

    const found = await foundServers(cwd, home);
    expect(found.map((entry) => [entry.app, entry.servers.map((server) => server.id)])).toEqual([
      ["claude-code", ["linear", "local"]],
      ["codex", ["db"]],
      ["cursor", ["repo"]],
      ["vscode", ["gh"]],
      ["gemini", ["own"]],
    ]);
    expect(found[0]?.path).toBe(join(home, ".claude.json"));
    expect(found[0]?.servers[0]?.server).toMatchObject({ url: "https://mcp.linear.app/mcp" });
    expect(found[1]?.servers[0]?.fields).toMatchObject([{ key: "KEY", value: "s3" }]);
    const fieldOf = (app: string) =>
      found.find((entry) => entry.app === app)?.servers[0]?.fields[0];
    expect(fieldOf("cursor")).toMatchObject({ key: "MCP_SET_VARIABLE", required: true });
    expect(fieldOf("cursor")?.value).toBeUndefined();
    expect(fieldOf("gemini")?.value).toBe("s3cret");
  } finally {
    delete process.env.MCP_SET_VARIABLE;
    if (roaming !== undefined) process.env.APPDATA = roaming;
    await rm(home, { recursive: true, force: true });
  }
});
