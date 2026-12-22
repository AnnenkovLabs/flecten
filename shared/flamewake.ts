import { z } from "zod";

// Contract of Flamewake inside Flecten: the voice agent of the desktop runs as a child of flectend.
// `Tell` goes from the engine to the page, `Ask` the other way. The engine speaks both as JSON lines
// on its pipes (flamewake/docs/ROOM.md); the daemon passes them on over the workspace streams.

export const FlamewakeSettingsSchema = z.object({
  /** True when a Fireworks key is set. The key itself never leaves the daemon. */
  key: z.boolean(),
  lang: z.enum(["ru", "uk", "en"]),
  usd_per_hour: z.number().positive(),
  /** Programs whose windows the model never sees. */
  private: z.array(z.string()),
  /** Names and words the person often says. */
  terms: z.array(z.string()),
  talk_key: z.string().min(1),
  mic: z.string().nullable(),
  calm: z.boolean(),
  /** The first evening is over. */
  met: z.boolean(),
});

/** The parts of the system the engine needs. `check` and `fix` take them as `what`. */
export const FlamewakeNeedSchema = z.enum([
  "key",
  "ears",
  "plugin",
  "accessibility",
  "screen",
  "microphone",
]);

export const FlamewakeTellSchema = z.discriminatedUnion("type", [
  z.object({
    type: z.literal("hello"),
    system: z.enum(["linux", "macos", "windows"]),
    version: z.string(),
    settings: FlamewakeSettingsSchema,
    mics: z.array(z.string()),
    /** What matters on this system, in the order to set up. */
    needs: z.array(FlamewakeNeedSchema),
  }),
  z.object({
    type: z.literal("state"),
    state: z.enum(["off", "listening", "thinking", "working", "waiting", "needs"]),
    text: z.string().default(""),
  }),
  /** Loudness of the voice 0..1, up to 30 a second. Never stored. */
  z.object({ type: z.literal("level"), value: z.number() }),
  /** Words while the person speaks. Never stored. */
  z.object({ type: z.literal("heard"), firm: z.string(), loose: z.string(), done: z.boolean() }),
  z.object({
    type: z.literal("said"),
    id: z.number(),
    text: z.string(),
    kind: z.enum(["task", "dictation", "typed", "line"]),
    at: z.number(),
    /** Name of the line that asked, for `kind: "line"`. */
    from: z.string().optional(),
  }),
  z.object({
    type: z.literal("act"),
    said: z.number(),
    id: z.string(),
    text: z.string(),
    state: z.enum(["now", "done", "failed", "cancelled"]),
    why: z.string(),
  }),
  z.object({ type: z.literal("answer"), said: z.number(), text: z.string() }),
  /** The countdown before something that cannot be undone. `left` 0 means it is over. */
  z.object({ type: z.literal("fuse"), text: z.string(), left: z.number(), total: z.number() }),
  z.object({ type: z.literal("notes"), items: z.array(z.string()) }),
  z.object({ type: z.literal("spent"), hour: z.number(), limit: z.number() }),
  z.object({
    type: z.literal("check"),
    what: z.union([FlamewakeNeedSchema, z.literal("study")]),
    ok: z.boolean(),
    text: z.string(),
    progress: z.number(),
  }),
  z.object({ type: z.literal("study"), text: z.string() }),
  /** The person asked for the page, or it has to be seen. */
  z.object({ type: z.literal("show") }),
  /** For the daemon only: Flamewake hands work to another part of Flecten. */
  z.object({ type: z.literal("pass"), id: z.string(), to: z.string(), text: z.string() }),
  /** For the daemon only: a task from a line is over. */
  z.object({
    type: z.literal("finished"),
    task: z.string(),
    ok: z.boolean(),
    text: z.string(),
  }),
]);

export const FlamewakeAskSchema = z.discriminatedUnion("type", [
  /** Asks for hello, notes, the past talk, spent and state again. */
  z.object({ type: z.literal("ready") }),
  z.object({ type: z.literal("say"), text: z.string().min(1).max(8000) }),
  z.object({ type: z.literal("talk"), on: z.boolean() }),
  z.object({ type: z.literal("stop") }),
  z.object({ type: z.literal("clear") }),
  /** Empty `new` forgets the note, empty `old` adds one. */
  z.object({ type: z.literal("note"), old: z.string(), new: z.string() }),
  z.object({
    type: z.literal("set"),
    name: FlamewakeSettingsSchema.keyof(),
    value: z.unknown(),
  }),
  z.object({ type: z.literal("check"), what: z.union([FlamewakeNeedSchema, z.literal("all")]) }),
  z.object({ type: z.literal("fix"), what: FlamewakeNeedSchema }),
  z.object({ type: z.literal("study") }),
  /** The page is in front of the person: answers are read there and not drawn on the desktop. */
  z.object({ type: z.literal("home"), on: z.boolean() }),
]);

/** What only the daemon sends to the engine, next to every `Ask`. */
export const FlamewakeDaemonAskSchema = z.discriminatedUnion("type", [
  /** Whom `pass` can reach, by name. */
  z.object({
    type: z.literal("flecten"),
    lines: z.array(z.string()),
    projects: z.array(z.string()),
  }),
  /** The answer to `pass`: accepted, or why not. */
  z.object({ type: z.literal("passed"), id: z.string(), ok: z.boolean(), text: z.string() }),
  /** Later news about passed work. It starts a turn. */
  z.object({ type: z.literal("told"), from: z.string(), text: z.string() }),
  /** A line asks for work on the desktop. It waits until the person's own work is over. */
  z.object({ type: z.literal("task"), id: z.string(), from: z.string(), text: z.string() }),
  z.object({ type: z.literal("drop"), id: z.string() }),
  z.object({ type: z.literal("quit") }),
]);

/** What the daemon knows about the engine, sent to every workspace as `flamewake.changed`. */
export const FlamewakeStatusSchema = z.object({
  /** `missing`: this build or machine has no engine, so the UI hides Flamewake. */
  status: z.enum(["missing", "off", "starting", "on", "failed"]),
  /** One plain sentence for `failed`. */
  error: z.string().nullable(),
});

export type FlamewakeSettings = z.infer<typeof FlamewakeSettingsSchema>;
export type FlamewakeNeed = z.infer<typeof FlamewakeNeedSchema>;
export type FlamewakeTell = z.infer<typeof FlamewakeTellSchema>;
export type FlamewakeAsk = z.infer<typeof FlamewakeAskSchema>;
export type FlamewakeDaemonAsk = z.infer<typeof FlamewakeDaemonAskSchema>;
export type FlamewakeStatus = z.infer<typeof FlamewakeStatusSchema>;
