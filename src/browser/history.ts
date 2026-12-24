import { randomUUID } from "node:crypto";
import { appendFile, mkdir, readFile, rm } from "node:fs/promises";
import { join } from "node:path";
import { type Visit, VisitSchema } from "../../shared/browser-library";
import { atomicWrite } from "../util/atomic";

/** The pages the agent browser visited: one line per visit, shared by the runtimes of a profile. */

const DAY_MS = 86_400_000;
const AGAIN_MS = 5_000;
const HIDDEN = "hidden";
const SECRETS = new Set([
  "code",
  "token",
  "access_token",
  "id_token",
  "password",
  "key",
  "sig",
  "signature",
  "session",
]);

function hide(params: URLSearchParams): boolean {
  let found = false;
  for (const name of new Set(params.keys())) {
    if (!SECRETS.has(name.toLowerCase())) continue;
    params.set(name, HIDDEN);
    found = true;
  }
  return found;
}

/** The address as it is kept, or nothing for pages that are not worth keeping. */
export function keptUrl(address: string): string | undefined {
  let url: URL;
  try {
    url = new URL(address);
  } catch {
    return undefined;
  }
  if (!["http:", "https:", "file:"].includes(url.protocol)) return undefined;
  url.username = "";
  url.password = "";
  hide(url.searchParams);
  // Sign-in answers also come after the `#`.
  const fragment = new URLSearchParams(url.hash.slice(1));
  if (hide(fragment)) url.hash = fragment.toString();
  return url.href;
}

export interface VisitQuery {
  find?: string | undefined;
  before?: number | undefined;
  limit?: number | undefined;
  /** Only the last so many days. */
  days?: number | undefined;
}

/** `days` is how long visits are kept, or where to read the current setting; 0 keeps none. */
export function openHistory(dir: string, days: number | (() => number | Promise<number>)) {
  const file = join(dir, "history.jsonl");
  const last = new Map<string, { url: string; at: number }>();
  const kept = async () => (typeof days === "number" ? days : days());

  async function read(): Promise<Visit[]> {
    const text = await readFile(file, "utf8").catch((error: NodeJS.ErrnoException) => {
      if (error.code === "ENOENT") return "";
      throw error;
    });
    return text.split("\n").flatMap((line) => {
      if (!line) return [];
      try {
        const visit = VisitSchema.safeParse(JSON.parse(line));
        return visit.success ? [visit.data] : [];
      } catch {
        return []; // A line cut off by a crash loses only itself.
      }
    });
  }

  // ponytail: a line another runtime appends during a rewrite is lost; lock the file if the
  // history ever has to be exact.
  async function keep(wanted: (visit: Visit) => boolean): Promise<void> {
    const all = await read();
    const left = all.filter(wanted);
    if (left.length === all.length) return;
    if (!left.length) return rm(file, { force: true });
    await atomicWrite(file, left.map((visit) => `${JSON.stringify(visit)}\n`).join(""), 0o600);
  }

  return {
    async add(visit: Omit<Visit, "id" | "at">): Promise<void> {
      if (!(await kept())) return;
      const url = keptUrl(visit.url);
      if (!url) return;
      const at = Date.now();
      const before = last.get(visit.sessionId);
      last.set(visit.sessionId, { url, at });
      if (before?.url === url && at - before.at < AGAIN_MS) return;
      const line = { id: randomUUID(), at, ...visit, url, title: visit.title.slice(0, 500) };
      await mkdir(dir, { recursive: true });
      await appendFile(file, `${JSON.stringify(line)}\n`, { mode: 0o600 });
    },
    /** Newest first. */
    async list({ find, before, limit = 500, days: recent }: VisitQuery = {}): Promise<Visit[]> {
      const window = Math.min(await kept(), recent ?? Number.POSITIVE_INFINITY);
      const since = Date.now() - window * DAY_MS;
      const needle = find?.toLowerCase();
      // Later lines first, so that visits of one millisecond stay newest first.
      return (await read())
        .reverse()
        .filter(
          (visit) =>
            window > 0 &&
            visit.at >= since &&
            (before === undefined || visit.at < before) &&
            (!needle || `${visit.title}\n${visit.url}`.toLowerCase().includes(needle)),
        )
        .sort((a, b) => b.at - a.at)
        .slice(0, limit);
    },
    async remove(ids: readonly string[]): Promise<void> {
      const gone = new Set(ids);
      await keep((visit) => !gone.has(visit.id));
    },
    /** Removes everything visited at or after `since`. */
    async clear(since: number): Promise<void> {
      last.clear();
      await keep((visit) => visit.at < since);
    },
    /** Drops what is older than the setting allows. */
    async prune(): Promise<void> {
      const window = await kept();
      const since = Date.now() - window * DAY_MS;
      await keep((visit) => window > 0 && visit.at >= since);
    },
  };
}

export type History = ReturnType<typeof openHistory>;
