import { existsSync } from "node:fs";
import { isAbsolute, join, relative } from "node:path";
import type { Event } from "../../core/types";
import type { LeafSessionEvent } from "../../core/types/event";
import { isObject } from "../../util/json";
import { normalizePath } from "./checks";

const WRITE_TOOLS = new Set(["write", "edit", "apply_patch", "notebook_edit"]);
const PATCH_MARKS = ["*** Add File: ", "*** Update File: ", "*** Move to: "];
const MAX_PROMPTS = 12;
const SESSIONS_SCANNED = 16;
const CACHED_SESSIONS = 64;

/** Where a review reads agent sessions of the project from. */
export interface ReviewSessionLogSource {
  list(options?: {
    limit?: number;
  }): Promise<Array<{ id: string; title: string; updatedAt: string }>>;
  read(id: string): Promise<Event[]>;
}

export interface SessionFacts {
  /** What the person asked for, oldest first: the request and later steering. */
  prompts: string[];
  /** Project-relative paths the session wrote, in first-write order. */
  files: string[];
}

export interface SessionWork {
  id: string;
  title: string;
  updatedAt: string;
  prompts: string[];
  /** Files the session wrote that still exist. */
  files: string[];
}

/** The session event inside worker and subagent envelopes. */
function leafEvent(event: Event): LeafSessionEvent | undefined {
  const inner = event.type === "worker.event" ? event.event : event;
  if (inner.type === "subagent.event") return inner.event;
  if (inner.type === "subagent.started" || inner.type === "subagent.finished") return undefined;
  return inner;
}

function projectPath(cwd: string, raw: string): string | undefined {
  const path = normalizePath(isAbsolute(raw) ? relative(cwd, raw) : raw);
  if (path.length === 0 || path === ".." || path.startsWith("../") || isAbsolute(path)) {
    return undefined;
  }
  return path;
}

/** Paths a successful write tool call names in its arguments and in its result. */
function writtenPaths(args: unknown, data: unknown): string[] {
  const paths: string[] = [];
  if (isObject(args)) {
    if (typeof args.path === "string") paths.push(args.path);
    if (typeof args.patch === "string") {
      for (const line of args.patch.split("\n")) {
        const mark = PATCH_MARKS.find((item) => line.startsWith(item));
        if (mark) paths.push(line.slice(mark.length).trim());
      }
    }
  }
  if (isObject(data)) {
    if (typeof data.path === "string") paths.push(data.path);
    for (const item of Array.isArray(data.files) ? data.files : []) {
      if (typeof item === "string") paths.push(item);
      else if (isObject(item) && typeof item.path === "string") paths.push(item.path);
    }
  }
  return paths;
}

/**
 * What a session log says about the work: the requests and the files written with write
 * tools, including those of workers and subagents.
 * ponytail: files changed through shell commands are not seen; add a snapshot diff if needed.
 */
export function sessionFacts(cwd: string, events: readonly Event[]): SessionFacts {
  const prompts: string[] = [];
  const files = new Set<string>();
  for (const event of events) {
    if (event.type === "session.started" || event.type === "steer.applied") {
      const internal = event.type === "session.started" && event.internal === true;
      const text = (event.type === "session.started" ? event.prompt : event.text).trim();
      const repeated = prompts[prompts.length - 1] === text;
      if (!internal && !repeated && text.length > 0 && prompts.length < MAX_PROMPTS) {
        prompts.push(text);
      }
      continue;
    }
    const leaf = leafEvent(event);
    if (leaf?.type !== "tool.finished" || !leaf.result.ok) continue;
    if (!WRITE_TOOLS.has(leaf.call.name)) continue;
    for (const raw of writtenPaths(leaf.call.args, leaf.result.data)) {
      const path = projectPath(cwd, raw);
      if (path) files.add(path);
    }
  }
  return { prompts, files: [...files] };
}

/** Reads a session log once per update: logs are long and the overview is asked for often. */
export class SessionFactsReader {
  readonly #cwd: string;
  readonly #source: ReviewSessionLogSource;
  readonly #cache = new Map<string, { stamp: string; facts: SessionFacts }>();

  constructor(cwd: string, source: ReviewSessionLogSource) {
    this.#cwd = cwd;
    this.#source = source;
  }

  async facts(id: string, stamp = ""): Promise<SessionFacts> {
    const hit = this.#cache.get(id);
    if (hit && stamp.length > 0 && hit.stamp === stamp) return hit.facts;
    const events = await this.#source.read(id).catch(() => []);
    const facts = sessionFacts(this.#cwd, events);
    if (this.#cache.size >= CACHED_SESSIONS) this.#cache.clear();
    this.#cache.set(id, { stamp, facts });
    return facts;
  }

  /** Files of a session that are still on disk. */
  existing(facts: SessionFacts): string[] {
    return facts.files.filter((path) => existsSync(join(this.#cwd, path)));
  }

  /** Recent sessions that left files behind, newest first. */
  async recent(limit: number): Promise<SessionWork[]> {
    const listed = await this.#source.list({ limit: SESSIONS_SCANNED }).catch(() => []);
    const found: SessionWork[] = [];
    for (const item of listed) {
      if (found.length >= limit) break;
      const facts = await this.facts(item.id, item.updatedAt);
      const files = this.existing(facts);
      if (files.length === 0) continue;
      found.push({ ...item, prompts: facts.prompts, files });
    }
    return found;
  }
}
