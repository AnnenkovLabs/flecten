import { existsSync, readFileSync } from "node:fs";
import { open } from "node:fs/promises";
import { join } from "node:path";
import type { z } from "zod";
import { atomicWrite } from "../util/atomic";
import { Mutex } from "../util/mutex";

export class Files {
  private writes = new Mutex();
  /** The text last written or read per file, so an unchanged one is not rewritten. */
  private written = new Map<string, string>();
  /** Per keyed log: the row of each id as it stands on disk. */
  private logged = new Map<string, Map<string, string>>();
  /** Logs holding superseded rows or a cut-off line: the next append rewrites them whole. */
  private stale = new Set<string>();
  constructor(readonly root: string) {}

  read<T>(name: string, schema: z.ZodType<T>, initial: T): T {
    const path = join(this.root, name);
    if (!existsSync(path)) return initial;
    const text = readFileSync(path, "utf8");
    this.written.set(name, text);
    return schema.parse(JSON.parse(text));
  }

  rows<T>(name: string, schema: z.ZodType<T>): T[] {
    const path = join(this.root, name);
    if (!existsSync(path)) return [];
    const lines = readFileSync(path, "utf8").split("\n");
    // A crash may cut the last line off; it is kept only if it is still whole.
    const tail = lines.pop();
    if (tail) {
      this.stale.add(name);
      if (parses(tail)) lines.push(tail);
    }
    return lines.filter(Boolean).map((row) => schema.parse(JSON.parse(row)));
  }

  /** A log in which the last row of an id wins and keeps the place of the first. */
  keyed<T extends { id: string }>(name: string, schema: z.ZodType<T>): T[] {
    const all = this.rows(name, schema);
    const latest = new Map(all.map((row) => [row.id, row]));
    if (latest.size < all.length) this.stale.add(name);
    this.logged.set(name, new Map([...latest].map(([id, row]) => [id, JSON.stringify(row)])));
    return [...latest.values()];
  }

  /** Appends the rows of a keyed log that are new or changed since they were last written. */
  update(name: string, rows: readonly { id: string }[]) {
    return this.writes.run(async () => {
      const logged = this.logged.get(name) ?? new Map<string, string>();
      this.logged.set(name, logged);
      const next = rows.map((row) => [row.id, JSON.stringify(row)] as const);
      const changed = next.filter(([id, text]) => logged.get(id) !== text);
      await this.extend(name, changed.map(([, text]) => text + "\n").join(""), () =>
        next.map(([, text]) => text + "\n").join(""),
      );
      for (const [id, text] of changed) logged.set(id, text);
    });
  }

  /** Appends the newest row of a log; `rows` is the whole log, for when it has to be rewritten. */
  add(name: string, rows: readonly unknown[]) {
    const all = [...rows];
    return this.writes.run(() =>
      this.extend(name, JSON.stringify(all.at(-1)) + "\n", () =>
        all.map((row) => JSON.stringify(row) + "\n").join(""),
      ),
    );
  }

  save(name: string, value: unknown) {
    return this.write(name, JSON.stringify(value) + "\n");
  }

  log(name: string, rows: readonly unknown[]) {
    return this.write(name, rows.map((row) => JSON.stringify(row) + "\n").join(""));
  }

  private write(name: string, text: string) {
    return this.writes.run(async () => {
      if (this.written.get(name) === text) return;
      // A failed write may or may not have replaced the file.
      this.written.delete(name);
      await atomicWrite(join(this.root, name), text, 0o600, AbortSignal.timeout(20000));
      this.written.set(name, text);
      this.stale.delete(name);
    });
  }

  private async extend(name: string, added: string, whole: () => string) {
    const path = join(this.root, name);
    const signal = AbortSignal.timeout(20000);
    this.written.delete(name);
    if (this.stale.has(name) || !existsSync(path)) {
      await atomicWrite(path, whole(), 0o600, signal);
    } else if (added) {
      // A failed append may leave half a line behind.
      this.stale.add(name);
      const file = await open(path, "a");
      try {
        await file.writeFile(added, { signal });
        await file.sync();
      } finally {
        await file.close();
      }
    }
    this.stale.delete(name);
  }

  settled() {
    return this.writes.run(async () => {});
  }
}

function parses(text: string) {
  try {
    JSON.parse(text);
    return true;
  } catch {
    return false;
  }
}

export function identifier(title: string, existing: { id: string }[], max = 40) {
  let base = "";
  for (const char of title.normalize("NFKD").toLowerCase()) {
    if ("abcdefghijklmnopqrstuvwxyz0123456789".includes(char)) base += char;
    else if (base && !base.endsWith("-")) base += "-";
  }
  base = base || "line";
  for (let i = 1; ; i++) {
    const suffix = i === 1 ? "" : "-" + i;
    const head = base.slice(0, max - suffix.length);
    const id = (head.endsWith("-") ? head.slice(0, -1) : head) + suffix;
    if (!existing.some((item) => item.id === id)) return id;
  }
}

export const minute = 60000;
export const day = 1440 * minute;
export const iso = (at = Date.now()) => new Date(at).toISOString();
export function localTimestamp(value: string) {
  return Date.parse(value.length === 10 ? value + "T00:00" : value);
}
