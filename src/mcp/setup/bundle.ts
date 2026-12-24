import { createHash } from "node:crypto";
import { existsSync } from "node:fs";
import { mkdir, mkdtemp, readFile, rename, rm, stat, writeFile } from "node:fs/promises";
import { homedir } from "node:os";
import { dirname, isAbsolute, join, resolve, sep } from "node:path";
import { z } from "zod";
import type { McpDraft } from "../../../shared/mcp";
import { mcpSavedIcon } from "../icon";
import { draftId, type FieldInput, finishDraft, substitute, tokenOf } from "./draft";
import { readZip, type ZipEntry } from "./zip";

const MAX_FILE = 200 * 1024 * 1024;

const Launch = z.object({
  command: z.string().optional(),
  args: z.array(z.string()).optional(),
  env: z.record(z.string(), z.string()).optional(),
});
const Scalar = z.union([z.string(), z.number(), z.boolean()]);
const Option = z.object({
  type: z.string(),
  title: z.string().optional(),
  description: z.string().optional(),
  required: z.boolean().optional(),
  default: z.union([Scalar, z.array(Scalar)]).optional(),
  sensitive: z.boolean().optional(),
});
const ManifestSchema = z
  .object({
    manifest_version: z.string().optional(),
    /** The name of `manifest_version` in older `.dxt` files. */
    dxt_version: z.string().optional(),
    name: z.string().min(1),
    display_name: z.string().optional(),
    version: z.string(),
    description: z.string(),
    author: z.object({ name: z.string() }),
    homepage: z.string().optional(),
    icon: z.string().optional(),
    server: z.object({
      type: z.enum(["node", "python", "binary", "uv"]),
      entry_point: z.string(),
      mcp_config: Launch.extend({
        platform_overrides: z.record(z.string(), Launch).optional(),
      }).optional(),
    }),
    user_config: z.record(z.string(), Option).optional(),
    compatibility: z.object({ platforms: z.array(z.string()).optional() }).optional(),
  })
  .refine((manifest) => manifest.manifest_version ?? manifest.dxt_version, "no manifest version");
type Manifest = z.infer<typeof ManifestSchema>;

async function extract(entries: ZipEntry[], folder: string): Promise<void> {
  await mkdir(dirname(folder), { recursive: true });
  const temporary = await mkdtemp(`${folder}.tmp-`);
  try {
    for (const entry of entries) {
      const path = join(temporary, entry.name);
      await mkdir(entry.directory ? path : dirname(path), { recursive: true });
      if (entry.directory) continue;
      const mode = entry.executable ? 0o755 : 0o644;
      await writeFile(path, entry.read(), { mode, flag: "wx" });
    }
    await rename(temporary, folder).catch((error: unknown) => {
      // Another call unpacked the same file first.
      if (!existsSync(folder)) throw error;
    });
  } finally {
    await rm(temporary, { recursive: true, force: true });
  }
}

function launch(manifest: Manifest) {
  const { type, entry_point: entry, mcp_config: config } = manifest.server;
  const override = config?.platform_overrides?.[process.platform];
  const command = override?.command ?? config?.command;
  const env = { ...config?.env, ...override?.env };
  if (command) return { command, args: override?.args ?? config?.args ?? [], env };
  if (type !== "uv") throw new Error("Invalid extension file: no command to start the server");
  return { command: "uv", args: ["run", "--directory", "${__dirname}", entry], env };
}

function bundleDraft(manifest: Manifest, folder: string): McpDraft {
  const { command, args, env } = launch(manifest);
  const home = homedir();
  const texts = [command, ...args, ...Object.values(env)];
  const known: [string, string][] = [
    ["${__dirname}", folder],
    ["${HOME}", home],
    ["${DESKTOP}", join(home, "Desktop")],
    ["${DOCUMENTS}", join(home, "Documents")],
    ["${DOWNLOADS}", join(home, "Downloads")],
    ["${/}", sep],
    ["${pathSeparator}", sep],
  ];
  const fields: FieldInput[] = [];
  const asked: [string, string][] = [];
  for (const [key, option] of Object.entries(manifest.user_config ?? {})) {
    const token = `\${user_config.${key}}`;
    if (!texts.some((text) => text.includes(token))) continue;
    // With `multiple` the person gives one value, used as one argument.
    const value = Array.isArray(option.default) ? option.default[0] : option.default;
    fields.push({
      key,
      label: (option.title || key).slice(0, 256),
      description: option.description?.slice(0, 2000),
      required: option.required ?? false,
      secret: option.sensitive ?? false,
      format:
        option.type === "directory"
          ? "folder"
          : option.type === "file" || option.type === "number" || option.type === "boolean"
            ? option.type
            : "string",
      value: value === undefined ? undefined : substitute(String(value), known),
    });
    asked.push([token, tokenOf(key)]);
  }
  const text = (value: string) => substitute(value, [...known, ...asked]);
  let program = text(command);
  // A program shipped inside the extension is written relative to its folder.
  if (!isAbsolute(program) && program.includes("/")) program = join(folder, program);
  if (process.platform === "win32" && existsSync(`${program}.exe`)) program = `${program}.exe`;
  const name = (manifest.display_name || manifest.name).slice(0, 256);
  // Only a file of the extension itself.
  const picture = manifest.icon ? join(folder, manifest.icon) : "";
  const icon = picture.startsWith(folder + sep) ? picture : undefined;
  const draft = finishDraft(
    {
      id: draftId(manifest.name, []),
      name,
      description: manifest.description.slice(0, 2000),
      ...(manifest.homepage ? { website: manifest.homepage.slice(0, 2048) } : {}),
      publisher: manifest.author.name.slice(0, 256),
      ...(icon ? { iconSource: icon } : {}),
      server: {
        kind: "local",
        command: program,
        args: args.map(text),
        env: Object.fromEntries(Object.entries(env).map(([key, value]) => [key, text(value)])),
        cwd: folder,
      },
      fields,
    },
    Bun.which,
  );
  if (!draft) throw new Error("Invalid extension file: the server does not fit the limits");
  return draft;
}

/** Unpacks an `.mcpb` or `.dxt` file under `targetRoot` and returns the server it brings. */
export async function openBundle(path: string, targetRoot: string): Promise<McpDraft> {
  const info = await stat(path);
  if (!info.isFile() || info.size > MAX_FILE)
    throw new Error("Invalid extension file: not a file of at most 200 MB");
  const data = await readFile(path);
  const entries = readZip(data);
  const listing = entries.find((entry) => entry.name === "manifest.json");
  if (!listing) throw new Error("Invalid extension file: no manifest.json");
  const manifest = ManifestSchema.parse(JSON.parse(listing.read().toString("utf8")));
  const platforms = manifest.compatibility?.platforms;
  if (platforms && !platforms.includes(process.platform))
    throw new Error("This extension does not support this operating system");
  const hash = createHash("sha256").update(data).digest("hex").slice(0, 12);
  const folder = join(resolve(targetRoot), `${draftId(manifest.name, [])}-${hash}`);
  if (!existsSync(folder)) await extract(entries, folder);
  const draft = bundleDraft(manifest, folder);
  const icon = draft.iconSource ? await mcpSavedIcon(draft.iconSource) : undefined;
  return icon ? { ...draft, icon } : draft;
}
