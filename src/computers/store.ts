import { readFileSync } from "node:fs";
import { rm } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import {
  ComputerIdSchema,
  type ComputerProject,
  ComputerProjectSchema,
  ComputerRouteSchema,
} from "../../shared/computers";
import { atomicWrite } from "../util/atomic";
import { Mutex } from "../util/mutex";
import { redact, registerRedactionSecret } from "../util/redact";
import { MacSchema } from "./wake";

const SNAPSHOT_MS = 60_000;

const Saved = z.object({
  id: ComputerIdSchema,
  name: z.string().min(1).max(80),
  named: z.boolean(),
  route: z.discriminatedUnion("kind", [
    z.object({ kind: z.literal("link"), url: z.url() }),
    z.object({
      kind: z.literal("ssh"),
      host: z.string().min(1),
      port: z.number().int().min(1).max(65535),
    }),
  ]),
  deviceId: z.string().min(1),
  version: z.string().nullable(),
  platform: z.string().nullable(),
  lastSeenAt: z.string().nullable(),
  /** What the computer told by itself, replaced as a whole by each report. Absent in older files. */
  addresses: z.array(z.url()).max(16).optional(),
  macs: z.array(MacSchema).max(8).optional(),
  features: z.array(z.string().max(32)).max(32).optional(),
  models: z.array(z.string().max(256)).max(5000).optional(),
  /** The way that worked last. */
  last: z.object({ kind: ComputerRouteSchema.shape.kind, key: z.string() }).optional(),
});
const Computers = Saved.array();
const Secrets = z.record(ComputerIdSchema, z.string().min(1));
const Projects = ComputerProjectSchema.array();
const serialize = (data: unknown) => `${JSON.stringify(data)}\n`;
export type SavedComputer = z.infer<typeof Saved>;

function read(path: string): unknown {
  try {
    return JSON.parse(readFileSync(path, "utf8"));
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return undefined;
    throw error;
  }
}

export class ComputerStore {
  readonly #dir: string;
  readonly #mutex = new Mutex();
  readonly #saved: Map<string, SavedComputer>;
  readonly #secrets: Record<string, string>;
  readonly #forget = new Map<string, () => void>();
  /** The folder list of each computer as it is on disk. */
  readonly #kept = new Map<string, string>();
  readonly #throttled = new Map<
    string,
    { timer: ReturnType<typeof setTimeout>; next?: ComputerProject[] }
  >();

  constructor(
    profile: string,
    private readonly log: (line: string) => void,
  ) {
    this.#dir = join(profile, "computers");
    const saved = Computers.parse(read(join(this.#dir, "computers.json")) ?? []);
    this.#secrets = Secrets.parse(read(join(this.#dir, "secrets.json")) ?? {});
    this.#saved = new Map(saved.map((entry) => [entry.id, entry]));
    for (const entry of saved) {
      const secret = this.#secrets[entry.id];
      if (secret) this.#forget.set(entry.id, registerRedactionSecret(secret));
    }
  }

  entries() {
    return [...this.#saved.values()].flatMap((saved) => {
      const secret = this.#secrets[saved.id];
      return secret ? [{ saved, secret, projects: this.#projects(saved.id) }] : [];
    });
  }

  #projects(id: string) {
    try {
      const stored = read(join(this.#dir, `${id}.json`));
      const projects = Projects.parse(stored);
      this.#kept.set(id, serialize(stored));
      return projects;
    } catch {
      return [];
    }
  }

  #write(file: string, data: unknown) {
    return atomicWrite(join(this.#dir, file), serialize(data), 0o600);
  }

  save(saved: SavedComputer, secret?: string) {
    return this.#mutex.run(async () => {
      if (secret !== undefined) {
        await this.#write("secrets.json", { ...this.#secrets, [saved.id]: secret });
        this.#secrets[saved.id] = secret;
      } else {
        const known = this.#saved.get(saved.id);
        if (!known || serialize(known) === serialize(saved)) return;
      }
      const next = new Map(this.#saved).set(saved.id, saved);
      await this.#write("computers.json", [...next.values()]);
      this.#saved.set(saved.id, saved);
      if (secret !== undefined) this.#forget.set(saved.id, registerRedactionSecret(secret));
    });
  }

  /** Writes a computer's folder list at most once a minute; only the latest one matters. */
  keepProjects(id: string, projects: ComputerProject[]) {
    const waiting = this.#throttled.get(id);
    if (waiting) {
      waiting.next = projects;
      return;
    }
    if (serialize(projects) === this.#kept.get(id)) return;
    void this.#writeProjects(id, projects);
    const timer = setTimeout(() => {
      const next = this.#throttled.get(id)?.next;
      this.#throttled.delete(id);
      if (next) this.keepProjects(id, next);
    }, SNAPSHOT_MS);
    this.#throttled.set(id, { timer });
  }

  /** Writes a list still waiting for its minute, such as when the connection is lost. */
  flushProjects(id: string) {
    const waiting = this.#throttled.get(id);
    if (!waiting?.next) return;
    void this.#writeProjects(id, waiting.next);
    delete waiting.next;
  }

  #writeProjects(id: string, projects: ComputerProject[]) {
    return this.#mutex
      .run(async () => {
        const text = serialize(projects);
        if (!this.#saved.has(id) || text === this.#kept.get(id)) return;
        await this.#write(`${id}.json`, projects);
        this.#kept.set(id, text);
      })
      .catch((error: unknown) => this.log(`computers: ${redact(String(error))}`));
  }

  remove(id: string) {
    return this.#mutex.run(async () => {
      const next = new Map(this.#saved);
      next.delete(id);
      await this.#write("computers.json", [...next.values()]);
      this.#saved.delete(id);
      const { [id]: _removed, ...secrets } = this.#secrets;
      await this.#write("secrets.json", secrets);
      delete this.#secrets[id];
      this.#forget.get(id)?.();
      this.#forget.delete(id);
      await rm(join(this.#dir, `${id}.json`), { force: true });
      this.#kept.delete(id);
    });
  }

  /** Waits for the writes under way, so nothing lands after the daemon is gone. */
  stop() {
    for (const [id, { timer }] of this.#throttled) {
      clearTimeout(timer);
      this.flushProjects(id);
    }
    this.#throttled.clear();
    return this.#mutex.run(async () => {
      for (const forget of this.#forget.values()) forget();
      this.#forget.clear();
    });
  }
}
