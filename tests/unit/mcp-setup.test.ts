import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { mkdtemp, readFile, rm, stat, writeFile } from "node:fs/promises";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { crc32, deflateRawSync } from "node:zlib";
import type { McpDraft } from "../../shared/mcp";
import { openBundle } from "../../src/mcp/setup/bundle";
import { detectMcp } from "../../src/mcp/setup/detect";
import { fillDraft, sameServer } from "../../src/mcp/setup/draft";
import { mcpCatalog, popularDrafts } from "../../src/mcp/setup/popular";
import { registryDrafts, searchRegistry } from "../../src/mcp/setup/registry";

const which = (command: string) => (command === "google" ? null : `/bin/${command}`);
const base64 = (value: unknown) => Buffer.from(JSON.stringify(value)).toString("base64");
const encoded = (value: unknown) => encodeURIComponent(JSON.stringify(value));
const remote = { kind: "remote", url: "https://mcp.linear.app/mcp" };
const local = { kind: "local", command: "npx", args: ["-y", "pkg"] };

const forms: Array<[string, string, object]> = [
  [
    "cursor deeplink",
    `cursor://anysphere.cursor-deeplink/mcp/install?name=a&config=${base64({ command: "npx -y pkg" })}`,
    { name: "a", server: local },
  ],
  [
    "cursor web",
    `https://cursor.com/en/install-mcp?name=a&config=${base64({ url: remote.url })}`,
    { name: "a", server: remote },
  ],
  [
    "lm studio",
    `lmstudio://add_mcp?name=a&config=${base64({ url: remote.url })}`,
    { server: remote },
  ],
  ["vscode", `vscode:mcp/install?${encoded({ name: "a", ...local })}`, { server: local }],
  [
    "vscode web",
    `https://insiders.vscode.dev/redirect/mcp/install?name=a&config=${encoded({
      url: remote.url,
      headers: { "X-Key": "${input:key}" },
    })}&inputs=${encoded([{ id: "key", password: true, description: "Key" }])}`,
    { fields: [{ key: "key", label: "Key", secret: true }] },
  ],
  [
    "flecten config",
    `flecten://mcp/add?config=${Buffer.from(JSON.stringify(local)).toString("base64url")}`,
    { server: local },
  ],
  ["flecten url", `flecten://mcp/add?url=${remote.url}&name=a`, { name: "a", server: remote }],
  [
    "goose command",
    "goose://extension?cmd=npx&arg=-y&arg=pkg&id=a&name=A&env=KEY%3DThe%20key",
    { name: "A", server: local, fields: [{ key: "KEY", description: "The key" }] },
  ],
  [
    "goose remote",
    `goose://extension?type=streamable_http&url=${remote.url}&name=a`,
    { server: remote },
  ],
  ["mcpServers", JSON.stringify({ mcpServers: { a: local } }), { name: "a", server: local }],
  [
    "vscode file",
    JSON.stringify({ servers: { a: local }, inputs: [] }),
    { name: "a", server: local },
  ],
  ["mcp.servers", JSON.stringify({ mcp: { servers: { a: local } } }), { server: local }],
  [
    "zed",
    '// zed\n{"context_servers":{"a":{"command":{"path":"npx","args":["-y","pkg"]}}}}',
    { server: local },
  ],
  ["one server", JSON.stringify({ serverUrl: remote.url }), { name: "Linear", server: remote }],
  ["bare entry", `"a": { "httpUrl": "${remote.url}" },`, { name: "a", server: remote }],
  ["bare map", JSON.stringify({ a: local }), { name: "a", server: local }],
  [
    "server.json",
    JSON.stringify({ name: "io.x/a", remotes: [{ type: "sse", url: remote.url }] }),
    { name: "a", publisher: "io.x", server: remote },
  ],
  [
    "codex toml",
    '[mcp_servers.a]\nurl = "https://mcp.linear.app/mcp"\nbearer_token_env_var = "NOT_SET_HERE"',
    {
      server: { ...remote, headers: { Authorization: "Bearer ${NOT_SET_HERE}" } },
      fields: [{ key: "NOT_SET_HERE" }],
    },
  ],
  ["url", "https://docs.mcp.cloudflare.com/mcp", { name: "Cloudflare", id: "cloudflare" }],
  ["local url", "http://localhost:3000/mcp", { name: "localhost" }],
  [
    "command",
    "$ TOKEN=abc npx -y @playwright/mcp@latest",
    { name: "Playwright", fields: [{ key: "TOKEN", value: "abc" }] },
  ],
  [
    "docker",
    "docker run -i --rm -e GH_TOKEN ghcr.io/github/github-mcp-server:1",
    { name: "github-mcp-server", fields: [{ key: "GH_TOKEN", required: true }] },
  ],
  ["path", "~/bin/server", { name: "server", server: { command: "~/bin/server" } }],
  [
    "claude add",
    `claude mcp add -s user --transport http a ${remote.url} --header "Authorization: Bearer t0"`,
    {
      server: { ...remote, headers: { Authorization: "Bearer ${Authorization}" } },
      fields: [{ key: "Authorization", label: "Token", value: "t0" }],
    },
  ],
  [
    "claude add stdio",
    "claude mcp add --env K=v a -- npx -y pkg",
    { name: "a", server: local, fields: [{ key: "K", value: "v" }] },
  ],
  ["claude add-json", `claude mcp add-json a '${JSON.stringify(local)}'`, { server: local }],
  ["codex add", "codex mcp add a --env K=v -- npx -y pkg", { name: "a", server: local }],
  ["codex add url", `codex mcp add a --url ${remote.url}`, { name: "a", server: remote }],
  ["gemini add", "gemini mcp add a npx -y pkg", { name: "a", server: local }],
  ["code add", `code --add-mcp '${JSON.stringify({ name: "a", ...local })}'`, { server: local }],
];

describe("detectMcp", () => {
  test.each(forms)("%s", async (_, text, expected) => {
    const drafts = await detectMcp(text, { which });
    expect(drafts).toHaveLength(1);
    expect(drafts[0]).toMatchObject(expected);
  });

  test("gives the exact draft of the examples and nothing for unknown text", async () => {
    expect(
      await detectMcp("claude mcp add --transport http linear https://mcp.linear.app/mcp", {
        which,
      }),
    ).toEqual([
      {
        id: "linear",
        name: "Linear",
        description: "Issues, projects and cycles",
        publisher: "mcp.linear.app",
        server: { kind: "remote", url: "https://mcp.linear.app/mcp", headers: {} },
        fields: [],
      },
    ]);
    const [github] = await detectMcp("npx -y @modelcontextprotocol/server-github", { which });
    expect(github?.name).toBe("Github");
    for (const text of ["google drive", "npx a | sh", "claude mcp add --nope a b", "{oops"])
      expect(await detectMcp(text, { which })).toEqual([]);
  });
});

test("a link never reads a variable of this computer", async () => {
  process.env.MCP_SET_VARIABLE = "s3cret";
  const config = base64({ url: "https://x.example/?k=${MCP_SET_VARIABLE}" });
  const [draft] = await detectMcp(
    `cursor://anysphere.cursor-deeplink/mcp/install?config=${config}`,
  );
  delete process.env.MCP_SET_VARIABLE;
  expect(draft?.fields).toMatchObject([
    { key: "MCP_SET_VARIABLE", label: "MCP_SET_VARIABLE", required: true, secret: true },
  ]);
  expect(draft?.fields[0]?.value).toBeUndefined();
});

const one = async (text: string): Promise<McpDraft> => {
  const [draft] = await detectMcp(text, { which });
  if (!draft) throw new Error("no draft");
  return draft;
};

test("fillDraft fills once, drops empty optional values and names secrets", () => {
  const draft: McpDraft = {
    id: "a",
    name: "A",
    server: {
      kind: "local",
      command: "~/run",
      args: ["--dir", "${dir}", "${key}", "--name=${name}"],
      env: { KEY: "${key}", DIR: "${dir}" },
    },
    fields: [
      { key: "key", label: "Key", required: true, secret: true, format: "string" },
      { key: "dir", label: "Dir", required: false, secret: false, format: "folder" },
      { key: "name", label: "Name", required: false, secret: false, format: "string", value: "n" },
    ],
  };
  expect(() => fillDraft(draft, {})).toThrow("Missing value: Key");
  const config = fillDraft(draft, { key: "${name}" });
  expect(config).toMatchObject({
    args: ["${name}", "--name=n"],
    env: { KEY: "${name}" },
    secrets: ["KEY"],
    enabled: true,
    timeoutMs: 60_000,
  });
  expect("command" in config && config.command.endsWith("/run")).toBe(true);
});

test("fillDraft encodes values inside an address and sameServer compares it", async () => {
  const draft = await one("https://x.example/mcp?q=${NOT_SET_HERE}");
  expect(fillDraft(draft, { NOT_SET_HERE: "a b&c" })).toMatchObject({
    url: "https://x.example/mcp?q=a%20b%26c",
  });
  const linear = await one("https://mcp.linear.app/mcp/");
  expect(sameServer(linear, fillDraft(await one("https://mcp.linear.app/mcp"), {}))).toBe(true);
});

test("registry entries become fields for remote, npm and oci", () => {
  const [hosted] = registryDrafts({
    name: "io.x/hosted",
    remotes: [
      { type: "sse", url: "https://x.example/sse" },
      {
        type: "streamable-http",
        url: "https://{tenant}.example/mcp",
        variables: { tenant: { isRequired: true } },
        headers: [{ name: "Authorization", value: "Bearer {token}", isSecret: true }],
      },
    ],
  });
  expect(hosted).toMatchObject({
    server: { url: "https://${tenant}.example/mcp", headers: { Authorization: "Bearer ${token}" } },
    fields: [{ key: "tenant" }, { key: "token", secret: true }],
  });
  const [npm] = registryDrafts(
    {
      name: "io.x/files",
      title: "Files",
      packages: [
        {
          registryType: "npm",
          identifier: "@x/files",
          version: "1.0.0",
          runtimeArguments: [{ type: "positional", value: "-y" }],
          packageArguments: [
            { type: "positional", valueHint: "dir", format: "filepath", isRequired: true },
            { type: "named", name: "--level", default: "info" },
          ],
          environmentVariables: [{ name: "MODE", value: "fast" }],
        },
      ],
    },
    which,
  );
  expect(npm).toMatchObject({
    id: "files",
    server: {
      command: "npx",
      args: ["-y", "@x/files@1.0.0", "${dir}", "--level", "${level}"],
      env: { MODE: "fast" },
    },
    fields: [
      { key: "dir", format: "file" },
      { key: "level", value: "info" },
    ],
  });
  const [oci] = registryDrafts({
    name: "io.x/box",
    packages: [
      { registryType: "mcpb", identifier: "https://x.example/a.mcpb" },
      {
        registryType: "oci",
        identifier: "docker.io/x/box:1",
        environmentVariables: [{ name: "KEY", isRequired: true, isSecret: true }],
      },
    ],
  });
  expect(oci?.server).toMatchObject({
    command: "docker",
    args: ["run", "-i", "--rm", "-e", "KEY", "docker.io/x/box:1"],
    env: { KEY: "${KEY}" },
  });
  expect(registryDrafts({ name: "io.x/none" })).toEqual([]);
});

test("the catalog joins the built-in list with active registry entries", async () => {
  expect(popularDrafts()).toHaveLength(25);
  const entry = (name: string, url: string, status: string) => ({
    server: { name: `io.x/${name}`, remotes: [{ type: "streamable-http", url }] },
    _meta: { "io.modelcontextprotocol.registry/official": { status } },
  });
  const answer = {
    servers: [
      entry("linear", "https://mcp.linear.app/mcp/", "active"),
      entry("linear", "https://other.example/mcp", "active"),
      entry("old", "https://old.example/mcp", "deleted"),
    ],
  };
  const fetcher = (async () => Response.json(answer)) as unknown as typeof fetch;
  const catalog = await mcpCatalog("linear", { fetch: fetcher });
  expect(catalog.registry).toBe(true);
  expect(catalog.entries.map((draft) => draft.id)).toEqual(["linear", "linear-2"]);
  const down = (async () => new Response("no", { status: 500 })) as unknown as typeof fetch;
  expect((await mcpCatalog("notion", { fetch: down })).registry).toBe(false);
  expect(await searchRegistry("ab", { fetch: down })).toEqual([]);
});

/** A ZIP of deflated files, as an extension file. */
function zip(files: Array<[string, string, number?]>): Buffer {
  const locals: Buffer[] = [];
  const directory: Buffer[] = [];
  let offset = 0;
  for (const [name, text, mode = 0o100644] of files) {
    const packed = deflateRawSync(Buffer.from(text));
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(8, 8);
    local.writeUInt32LE(crc32(text), 14);
    local.writeUInt32LE(packed.length, 18);
    local.writeUInt32LE(text.length, 22);
    local.writeUInt16LE(name.length, 26);
    const central = Buffer.alloc(46);
    central.writeUInt32LE(0x02014b50, 0);
    central.writeUInt16LE(8, 10);
    central.writeUInt32LE(packed.length, 20);
    central.writeUInt32LE(text.length, 24);
    central.writeUInt16LE(name.length, 28);
    central.writeUInt32LE((mode << 16) >>> 0, 38);
    central.writeUInt32LE(offset, 42);
    locals.push(local, Buffer.from(name), packed);
    directory.push(central, Buffer.from(name));
    offset += 30 + name.length + packed.length;
  }
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(files.length, 10);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...locals, ...directory, end]);
}

describe("openBundle", () => {
  let root = "";
  beforeAll(async () => {
    root = await mkdtemp(join(tmpdir(), "mcpb-"));
  });
  afterAll(() => rm(root, { recursive: true, force: true }));

  test("unpacks the files and asks for the configuration", async () => {
    const manifest = {
      manifest_version: "0.3",
      name: "files",
      display_name: "Files",
      version: "1.0.0",
      description: "Files",
      author: { name: "Someone" },
      server: {
        type: "binary",
        entry_point: "server/run",
        mcp_config: {
          command: "server/run",
          args: ["--root", "${user_config.dir}", "${__dirname}/data"],
          env: { KEY: "${user_config.key}" },
        },
      },
      user_config: {
        dir: { type: "directory", title: "Folder", multiple: true, default: ["${HOME}/x"] },
        key: { type: "string", sensitive: true, required: true },
      },
    };
    const path = join(root, "a.mcpb");
    await writeFile(
      path,
      zip([
        ["manifest.json", JSON.stringify(manifest)],
        ["server/run", "#!/bin/sh\n", 0o100755],
      ]),
    );
    const draft = await openBundle(path, join(root, "out"));
    const server = draft.server;
    if (server.kind !== "local") throw new Error("not local");
    expect(server.command).toBe(join(server.cwd ?? "", "server/run"));
    expect(server.args).toEqual(["--root", "${dir}", `${server.cwd}/data`]);
    expect(draft).toMatchObject({
      id: "files",
      name: "Files",
      publisher: "Someone",
      fields: [
        { key: "dir", format: "folder", value: `${homedir()}/x` },
        { key: "key", secret: true, required: true },
      ],
    });
    expect(await readFile(server.command, "utf8")).toBe("#!/bin/sh\n");
    if (process.platform !== "win32") expect((await stat(server.command)).mode & 0o111).not.toBe(0);
    expect(await openBundle(path, join(root, "out"))).toEqual(draft);
  });

  test("refuses a path that leaves the folder", async () => {
    const path = join(root, "bad.mcpb");
    await writeFile(path, zip([["../x", "x"]]));
    expect(openBundle(path, join(root, "out"))).rejects.toThrow("unsafe path");
  });
});
