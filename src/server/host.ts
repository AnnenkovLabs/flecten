import { existsSync, readFileSync } from "node:fs";
import { mkdir, rm } from "node:fs/promises";
import { hostname } from "node:os";
import { basename, join } from "node:path";
import { z } from "zod";
import { addServerProject, readProjectIndex, removeProject } from "../../shared/project-index.cjs";
import type { ServerState } from "../../shared/server";
import { CONFIG_FILE } from "../config/load";
import { ProviderConfigSchema } from "../config/schema";
import { DaemonError } from "../daemon/problem";
import { type WorkspaceRegistry, workspaceId } from "../daemon/workspaces";
import { atomicWrite } from "../util/atomic";
import { canonicalPath } from "../util/canonical-path";
import { redact } from "../util/redact";
import type { LinkHub } from "./hub";
import { ImportSchema, LinesImport } from "./lines-import";

const CLONE_TIMEOUT_MS = 10 * 60_000;
const NAME_CHARS = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._-";

const Meta = z.object({
  migratedAt: z.string().nullable().default(null),
  remotes: z.record(z.string(), z.string()).default({}),
});
const Settings = z
  .object({
    settings: z
      .object({
        config: z.record(z.string(), z.unknown()),
        info: z
          .object({ providers: z.array(z.object({ id: z.string(), apiKeySet: z.boolean() })) })
          .loose(),
      })
      .loose(),
  })
  .loose();
const Failure = z.object({ ok: z.literal(false), error: z.string().optional() });
const Clone = z.object({
  url: z.string().min(1).max(2048),
  name: z.string().min(1).max(100).optional(),
});
/** How the server names itself: `server.name` of the config, else the hostname. */
export function serverName(profile: string, env: Readonly<Record<string, string | undefined>>) {
  const path = env.FLECTEN_CONFIG || join(profile, CONFIG_FILE);
  const config = existsSync(path)
    ? z
        .object({ server: z.object({ name: z.string().min(1).max(80).optional() }).optional() })
        .parse(JSON.parse(readFileSync(path, "utf8")))
    : undefined;
  return config?.server?.name ?? (hostname() || "server");
}

function validName(name: string) {
  return (
    name.length > 0 &&
    !name.startsWith(".") &&
    !name.startsWith("-") &&
    [...name].every((char) => NAME_CHARS.includes(char))
  );
}

/** The commands `server.*` of a server host: its state, its own projects, credentials and a moved Lines. */
export class ServerHost {
  readonly #import: LinesImport;

  constructor(
    private readonly options: {
      profile: string;
      version: string;
      url: string;
      name: string;
      registry: WorkspaceRegistry;
      hub(): LinkHub | undefined;
      home(): string | undefined;
      stopLines(): Promise<void>;
      startLines(): Promise<void>;
      commandTimeoutMs: number;
    },
  ) {
    this.#import = new LinesImport({
      profile: options.profile,
      refused: () => Boolean(this.#meta().migratedAt) || this.#hasLines(),
      stopLines: options.stopLines,
      startLines: options.startLines,
      migrated: () => this.#saveMeta({ ...this.#meta(), migratedAt: new Date().toISOString() }),
    });
  }

  async run(command: Record<string, unknown>): Promise<unknown> {
    switch (command.type) {
      case "server.state":
        return this.state();
      case "server.clone":
        return this.clone(Clone.parse(command));
      case "server.remove":
        return this.remove(z.object({ path: z.string() }).parse(command).path);
      case "server.providers.copy":
        return this.copyProviders(command.providers);
      case "server.import":
        return this.#import.run(ImportSchema.parse(command));
      default:
        throw new DaemonError(422, "invalid_command", `unknown command: ${String(command.type)}`);
    }
  }

  async state(): Promise<ServerState> {
    const { profile, url, version, name } = this.options;
    const meta = this.#meta();
    const projects = readProjectIndex(profile)
      .projects.filter((project) => project.location === "server")
      .map(({ path, name }) => ({ path, name, remote: meta.remotes[path] ?? null }));
    const { settings } = Settings.parse(await this.#request({ type: "settings.get" }));
    return {
      name,
      version,
      url,
      computers: this.options.hub()?.computers() ?? [],
      projects,
      providers: settings.info.providers.filter((p) => p.apiKeySet).map((p) => p.id),
      migratedAt: meta.migratedAt,
    };
  }

  /** `git` itself must be able to reach the repository: there is no GitHub App credential yet. */
  async clone({ url, name }: z.infer<typeof Clone>) {
    const scp = !url.includes("://") && url.indexOf("@") > 0 && url.indexOf(":") > url.indexOf("@");
    const parsed = URL.parse(url);
    if (
      url.startsWith("-") ||
      (!scp && !["https:", "ssh:", "git:"].includes(parsed?.protocol ?? ""))
    )
      throw new Error("Use an https, ssh or git address.");
    const folder = name ?? basename(parsed?.pathname ?? url.split(":").pop() ?? "", ".git");
    if (!validName(folder))
      throw new Error("Choose a name of letters, digits, dots, dashes and underscores.");
    const root = join(this.options.profile, "projects");
    const target = join(root, folder);
    if (existsSync(target)) throw new Error(`${folder} already exists.`);
    await mkdir(root, { recursive: true, mode: 0o700 });
    const git = Bun.spawn(
      [
        "git",
        "-c",
        "protocol.ext.allow=never",
        "-c",
        "protocol.file.allow=never",
        "clone",
        "--",
        url,
        target,
      ],
      {
        env: { ...process.env, GIT_TERMINAL_PROMPT: "0" },
        stdout: "ignore",
        stderr: "pipe",
        signal: AbortSignal.timeout(CLONE_TIMEOUT_MS),
      },
    );
    const [code, stderr] = await Promise.all([git.exited, new Response(git.stderr).text()]);
    if (code !== 0) {
      await rm(target, { recursive: true, force: true });
      throw new Error(redact(stderr.trim().split("\n").slice(-3).join(" ") || "git clone failed"));
    }
    const path = canonicalPath(target);
    addServerProject(this.options.profile, path, folder);
    const meta = this.#meta();
    await this.#saveMeta({ ...meta, remotes: { ...meta.remotes, [path]: redact(url) } });
    return { project: { path, name: folder, remote: redact(url) } };
  }

  async remove(path: string) {
    const { profile, registry } = this.options;
    const project = readProjectIndex(profile).projects.find(
      (item) => item.path === path && item.location === "server",
    );
    if (!project) throw new Error("That is not a project of this server.");
    const workspace = registry.get(workspaceId(project.path));
    if (workspace && !(await workspace.restartable()))
      throw new Error("Wait for the work in this project to finish.");
    if (workspace) await registry.close(workspace.id);
    removeProject(profile, project.path);
    await rm(project.path, { recursive: true, force: true });
    const { [project.path]: _gone, ...remotes } = this.#meta().remotes;
    await this.#saveMeta({ ...this.#meta(), remotes });
    return {};
  }

  /** API-key providers only: a sign-in cannot be moved between machines. */
  async copyProviders(raw: unknown) {
    const providers = z.record(z.string(), ProviderConfigSchema).parse(raw);
    for (const [id, provider] of Object.entries(providers))
      if (!provider.apiKey) throw new Error(`${id} has no API key to copy.`);
    const { settings } = Settings.parse(await this.#request({ type: "settings.get" }));
    const saved = z.record(z.string(), z.unknown()).parse(settings.config.providers);
    await this.#request({
      type: "settings.save",
      config: { ...settings.config, providers: { ...saved, ...providers } },
    });
    return { providers: Object.keys(providers) };
  }

  /** The server's lines are its own once it has a second line or a line that has talked. */
  #hasLines() {
    const path = join(this.options.profile, "lines", "lines.json");
    if (!existsSync(path)) return false;
    const lines = z
      .array(z.object({ id: z.string() }))
      .parse(JSON.parse(readFileSync(path, "utf8")));
    return (
      lines.length > 1 ||
      lines.some((line) => {
        const journal = join(this.options.profile, "lines", line.id, "journal.jsonl");
        return existsSync(journal) && readFileSync(journal, "utf8").trim().length > 0;
      })
    );
  }

  async #request(command: Record<string, unknown>) {
    const home = this.options.home();
    if (!home) throw new Error("Lines is not running on this server.");
    const workspace = this.options.registry.open({ cwd: home });
    const reply: unknown = JSON.parse(
      await workspace.request(command as { type: string }, this.options.commandTimeoutMs),
    );
    const failed = Failure.safeParse(reply);
    if (failed.success) throw new Error(failed.data.error ?? "The command failed.");
    return reply;
  }

  #meta() {
    const path = join(this.options.profile, "server.json");
    return Meta.parse(existsSync(path) ? JSON.parse(readFileSync(path, "utf8")) : {});
  }

  #saveMeta(meta: z.infer<typeof Meta>) {
    return atomicWrite(
      join(this.options.profile, "server.json"),
      `${JSON.stringify(meta)}\n`,
      0o600,
    );
  }
}
