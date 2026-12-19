import { copyFile, type FileHandle, open } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import { ModelChoiceSchema } from "../../shared/model-choice";
import {
  type TwinCandidate,
  TwinCandidateSchema,
  TwinEntrySchema,
  type TwinSnapshot,
  TwinSourceIdSchema,
  type TwinTeach,
  TwinUsageSchema,
} from "../../shared/twin";
import { memoryDigest } from "../core/memory/sources";
import { projectPaths } from "../store/paths";
import { atomicWrite } from "../util/atomic";
import { Mutex } from "../util/mutex";
import { TwinLibrary, type TwinLibraryContent, twinHome } from "./library";

export const idleTraining = (): TwinSnapshot["training"] => ({
  state: "idle",
  message: "",
  sessions: 0,
  messages: 0,
  usage: { input: 0, output: 0, cached: 0 },
  provider: "",
  model: "",
});
const training = z.object({
  state: z.enum(["idle", "reading", "learning", "ready", "cancelled", "error"]),
  message: z.string().max(2000),
  sessions: z.number().int().min(0),
  messages: z.number().int().min(0),
  usage: TwinUsageSchema,
  provider: z.string(),
  model: z.string(),
});
const projectFields = {
  enabled: z.boolean(),
  trainingModel: ModelChoiceSchema.optional(),
  sourceIds: z.array(TwinSourceIdSchema).max(12),
  candidates: z.array(TwinCandidateSchema).max(100),
  training,
};
const ProjectSchema = z.object({ version: z.literal(3), ...projectFields }).strict();
/** Version 2 kept the persona inside the project. Its traits move to the shared library as hints. */
const LegacySchema = z
  .object({
    version: z.literal(2),
    ...projectFields,
    entries: z.array(TwinEntrySchema).max(200),
    processed: z.array(z.string().max(64)).max(50_000),
  })
  .strict();
const StoredSchema = z.discriminatedUnion("version", [ProjectSchema, LegacySchema]);

/** What this project decided, together with the cases every project shares. */
export type TwinState = Omit<z.infer<typeof ProjectSchema>, "version"> & TwinLibraryContent;
export const emptyTwinState = (): TwinState => ({
  enabled: false,
  sourceIds: [],
  candidates: [],
  entries: [],
  processed: [],
  training: idleTraining(),
});

// ponytail: 50,000 message hashes; add a source cursor if long-running imports exceed this bound.
const withProcessed = (current: readonly string[], added: readonly string[]): string[] =>
  [...new Set([...current, ...added])].slice(-50_000);

/** Switches, sources and training status belong to the project; cases belong to the person. */
export class TwinStateStore {
  readonly library: TwinLibrary;
  readonly #path: string;
  readonly #mutex = new Mutex();
  #project = "";

  constructor(cwd: string, home?: string) {
    this.#path = join(projectPaths(cwd).flecten, "twin.json");
    this.library = new TwinLibrary(twinHome(home));
  }

  async load(): Promise<TwinState> {
    try {
      const stored = await this.#readProject();
      if (!stored) return { ...emptyTwinState(), ...(await this.library.read()) };
      if (stored.version === 2) return await this.#migrate(stored);
      const { version: _version, ...project } = stored;
      return {
        ...project,
        training: settledTraining(project.training),
        ...(await this.library.read()),
      };
    } catch (error) {
      throw new Error(
        `Twin state is unavailable; the original file was preserved: ${error instanceof Error ? error.message : String(error)}`,
      );
    }
  }

  /** Cases another project learned meanwhile, merged into the state this project holds. */
  async refreshed(state: TwinState): Promise<TwinState> {
    const content = await this.library.changed();
    return content ? { ...state, ...content } : state;
  }

  save(previous: TwinState, next: TwinState, signal?: AbortSignal): Promise<TwinState> {
    return this.#mutex.run(async () => {
      const content: TwinLibraryContent = { entries: next.entries, processed: next.processed };
      await this.#writeProject(next, signal);
      if (previous.entries === next.entries && previous.processed === next.processed)
        return { ...next, ...content };
      try {
        const merged = (current: TwinLibraryContent) => merge(current, previous, next);
        return { ...next, ...(await this.library.update(merged, signal)) };
      } catch (error) {
        // The project must not claim to have learned what the library never took.
        await this.#writeProject(previous).catch(() => undefined);
        throw error;
      }
    });
  }

  async #readProject(): Promise<z.infer<typeof StoredSchema> | undefined> {
    let handle: FileHandle | undefined;
    try {
      handle = await open(this.#path, "r");
      const metadata = await handle.stat();
      if (!metadata.isFile() || metadata.size > 4 * 1024 * 1024)
        throw new Error("Twin state exceeds its storage boundary");
      return StoredSchema.parse(JSON.parse(await handle.readFile("utf8")));
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === "ENOENT") return undefined;
      throw error;
    } finally {
      await handle?.close();
    }
  }

  async #migrate(legacy: z.infer<typeof LegacySchema>): Promise<TwinState> {
    const { version: _version, entries, processed: _processed, ...project } = legacy;
    await copyFile(this.#path, `${this.#path}.v2.bak`);
    // Old hashes are dropped on purpose: the same history is read again, now with the work in it.
    const content = await this.library.update((current) => {
      const known = new Set(current.entries.map((entry) => entry.id));
      return {
        ...current,
        entries: [...current.entries, ...entries.filter((entry) => !known.has(entry.id))],
      };
    });
    const state = { ...project, training: settledTraining(project.training), ...content };
    await this.#writeProject(state);
    return state;
  }

  async #writeProject(state: TwinState, signal?: AbortSignal): Promise<void> {
    const { entries: _entries, processed: _processed, ...project } = state;
    const text = `${JSON.stringify(ProjectSchema.parse({ version: 3, ...project }))}\n`;
    if (text === this.#project) return;
    await atomicWrite(this.#path, text, 0o600, signal);
    this.#project = text;
  }
}

function settledTraining(current: TwinState["training"]): TwinState["training"] {
  if (current.state === "error") return { ...current, state: "idle", message: "" };
  if (current.state !== "reading" && current.state !== "learning") return current;
  return {
    ...current,
    state: "cancelled",
    message: "Learning was interrupted. Start a new import to continue.",
  };
}

/** Applies only what this save changed, so entries learned by another project survive. */
function merge(
  current: TwinLibraryContent,
  previous: TwinState,
  next: TwinState,
): TwinLibraryContent {
  const before = new Map(previous.entries.map((entry) => [entry.id, entry]));
  const kept = new Set(next.entries.map((entry) => entry.id));
  const changed = new Map(
    next.entries
      .filter((entry) => before.get(entry.id) !== entry)
      .map((entry) => [entry.id, entry]),
  );
  const entries = current.entries.flatMap((entry) => {
    if (before.has(entry.id) && !kept.has(entry.id)) return [];
    const edited = changed.get(entry.id);
    if (!edited) return [entry];
    changed.delete(entry.id);
    if (before.has(entry.id) && edited.revision <= entry.revision)
      throw new Error("Twin revision conflict. Reload before editing this trait.");
    return [before.has(entry.id) ? edited : entry];
  });
  const missing = [...changed.values()].filter((entry) => !before.has(entry.id));
  return {
    entries: [...entries, ...missing],
    processed: withProcessed(current.processed, next.processed),
  };
}

export interface TwinAdditions {
  candidates: readonly TwinCandidate[];
  digests: readonly string[];
  /** Generalizations the user's newer words disprove. The cases under them stay. */
  retired?: readonly string[];
}

/** Adds what was learned. When the library is full, the oldest bare summaries leave first. */
export function mergeTwinAdditions(
  state: TwinState,
  learned: TwinAdditions,
  maxEntries: number,
  strictRoom = false,
): Pick<TwinState, "entries" | "candidates" | "processed"> & { accepted: TwinCandidate[] } {
  const retired = new Set(learned.retired ?? []);
  let current = state.entries.filter(
    (entry) => !retired.has(entry.id) || entry.layer === "case" || entry.layer === "rule",
  );
  const known = new Set(current.map((entry) => entry.id));
  const additions = learned.candidates.filter((c) => !known.has(c.id) && !!known.add(c.id));
  const overflow = current.length + additions.length - maxEntries;
  if (overflow > 0) {
    const leaving = new Set(
      current
        .filter((entry) => entry.layer === "hint")
        .sort((a, b) => a.updatedAt.localeCompare(b.updatedAt))
        .slice(0, overflow)
        .map((entry) => entry.id),
    );
    current = current.filter((entry) => !leaving.has(entry.id));
  }
  const room = Math.max(0, maxEntries - current.length);
  if (strictRoom && room === 0 && additions.length > 0)
    throw new Error("Twin profile is full. Remove obsolete traits before learning more.");
  const accepted = additions.slice(0, room);
  const candidateKnown = new Set([...known, ...state.candidates.map((c) => c.id)]);
  const now = new Date().toISOString();
  return {
    entries: [...current, ...accepted.map((c) => ({ ...c, revision: 1, updatedAt: now }))],
    candidates: [
      ...state.candidates,
      ...additions
        .slice(room)
        .filter((c) => !candidateKnown.has(c.id) && !!candidateKnown.add(c.id)),
    ].slice(0, 100),
    processed: learned.digests.length
      ? withProcessed(state.processed, learned.digests)
      : state.processed,
    accepted,
  };
}

/** The user wrote this one by hand, so it is a rule, with their own edit as the example. */
export function buildTaughtTwinCandidate(parsed: TwinTeach): TwinCandidate {
  const quote = parsed.content;
  return {
    id: memoryDigest(JSON.stringify(parsed)).slice(0, 40),
    kind: "lesson",
    layer: "rule",
    reaction: parsed.reaction ?? "calm",
    strength: parsed.strength ?? 2,
    voice: parsed.voice ?? parsed.content.slice(0, 600),
    summary: parsed.summary,
    content: parsed.content,
    appliesWhen: parsed.appliesWhen,
    before: parsed.before ?? "",
    after: parsed.after ?? "",
    basis: [],
    evidence: [
      {
        sourceId: "flecten",
        sessionId: "twin-editor",
        reference: parsed.path ?? "Twin profile editor",
        digest: memoryDigest(quote),
        quote,
      },
    ],
  };
}
