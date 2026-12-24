import { readFile, stat } from "node:fs/promises";
import { homedir } from "node:os";
import { join } from "node:path";
import type { MCP_APPS, McpDraft } from "../../../shared/mcp";
import { mapDrafts, parseJson, pick } from "./config-json";
import { tomlDrafts } from "./config-toml";
import type { DraftContext } from "./source";

const MAX_BYTES = 5 * 1024 * 1024;
type App = (typeof MCP_APPS)[number];
type Reader = (text: string, context: DraftContext) => McpDraft[];

const json =
  (maps: (value: unknown) => unknown[], inputs?: string): Reader =>
  (text, context) => {
    const value = parseJson(text);
    return maps(value).flatMap((map) =>
      mapDrafts(map, inputs ? pick(value, inputs) : undefined, context),
    );
  };
const mcpServers = json((value) => [pick(value, "mcpServers")]);
const vscode = json((value) => [pick(value, "servers")], "inputs");

/** Where each program keeps its servers, in the order that wins for one id. */
function sources(cwd: string, home: string): Array<[App, string, Reader, "project"?]> {
  const appData =
    process.platform === "win32"
      ? (process.env.APPDATA ?? join(home, "AppData", "Roaming"))
      : process.platform === "darwin"
        ? join(home, "Library", "Application Support")
        : join(home, ".config");
  const zed = process.platform === "win32" ? join(appData, "Zed") : join(home, ".config", "zed");
  const claudeCode = json((value) => [
    pick(value, "mcpServers"),
    pick(pick(pick(value, "projects"), cwd), "mcpServers"),
  ]);
  return [
    ["claude-code", join(home, ".claude.json"), claudeCode],
    ["claude-code", join(cwd, ".mcp.json"), mcpServers, "project"],
    ["claude-desktop", join(appData, "Claude", "claude_desktop_config.json"), mcpServers],
    [
      "codex",
      join(home, ".codex", "config.toml"),
      (text, context) => tomlDrafts(text, context) ?? [],
    ],
    ["cursor", join(home, ".cursor", "mcp.json"), mcpServers],
    ["cursor", join(cwd, ".cursor", "mcp.json"), mcpServers, "project"],
    ["vscode", join(appData, "Code", "User", "mcp.json"), vscode],
    ["vscode", join(cwd, ".vscode", "mcp.json"), vscode, "project"],
    ["windsurf", join(home, ".codeium", "windsurf", "mcp_config.json"), mcpServers],
    ["gemini", join(home, ".gemini", "settings.json"), mcpServers],
    ["zed", join(zed, "settings.json"), json((value) => [pick(value, "context_servers")])],
  ];
}

async function readSmall(path: string): Promise<string | undefined> {
  try {
    const info = await stat(path);
    return info.isFile() && info.size <= MAX_BYTES ? await readFile(path, "utf8") : undefined;
  } catch {
    return undefined;
  }
}

/** Servers saved in other programs on this computer. Secret values stay in the field values. */
export async function foundServers(
  cwd: string,
  home: string = homedir(),
): Promise<Array<{ app: App; path: string; servers: McpDraft[] }>> {
  const apps = new Map<App, { path: string; servers: Map<string, McpDraft> }>();
  for (const [app, path, read, project] of sources(cwd, home)) {
    const text = await readSmall(path);
    if (text === undefined) continue;
    let drafts: McpDraft[];
    try {
      drafts = read(text, {
        which: Bun.which,
        taken: new Set(),
        skipDisabled: true,
        // The program that owns a home file already gives these variables to the same server.
        ...(project ? {} : { env: process.env }),
      });
    } catch {
      continue;
    }
    if (drafts.length === 0) continue;
    const entry = apps.get(app) ?? { path, servers: new Map<string, McpDraft>() };
    for (const draft of drafts)
      if (!entry.servers.has(draft.id)) entry.servers.set(draft.id, draft);
    apps.set(app, entry);
  }
  return [...apps].map(([app, { path, servers }]) => ({
    app,
    path,
    servers: [...servers.values()],
  }));
}
