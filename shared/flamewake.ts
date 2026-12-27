import { z } from "zod";

// Contract of Flamewake inside Flecten: the voice agent of the desktop runs as a child of flectend.
// `Tell` goes from the engine to the page, `Ask` the other way. The engine speaks both as JSON lines
// on its pipes (flamewake/docs/ROOM.md); the daemon passes them on over the workspace streams.

/** A model of a provider that is set up in Flecten. */
export const FlamewakeModelSchema = z.object({
  provider: z.string().min(1),
  model: z.string().min(1),
});

export const FlamewakeSettingsSchema = z.object({
  /** True when a Fireworks key is set. The key itself never leaves the daemon. */
  key: z.boolean(),
  /** What Flamewake thinks with. Null: its own model at Fireworks, with the key above. */
  model: FlamewakeModelSchema.nullable(),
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

const TextPartSchema = z.object({ type: z.literal("text"), text: z.string() });
const ImagePartSchema = z.object({
  type: z.literal("image_url"),
  /** A data URL. */
  image_url: z.object({ url: z.string() }),
});

export const FlamewakeMessageSchema = z.discriminatedUnion("role", [
  z.object({ role: z.literal("system"), content: z.string() }),
  z.object({
    role: z.literal("user"),
    content: z.union([
      z.string(),
      z.array(z.discriminatedUnion("type", [TextPartSchema, ImagePartSchema])),
    ]),
  }),
  z.object({
    role: z.literal("assistant"),
    content: z.string(),
    tool_calls: z.array(
      z.object({
        id: z.string(),
        function: z.object({ name: z.string(), arguments: z.string() }),
      }),
    ),
  }),
  z.object({ role: z.literal("tool"), tool_call_id: z.string(), content: z.string() }),
]);

export const FlamewakeToolSchema = z.object({
  function: z.object({
    name: z.string(),
    description: z.string(),
    parameters: z.record(z.string(), z.unknown()),
  }),
});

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
  /** Speech recognition cannot keep up, the microphone was closed. Never stored. */
  z.object({ type: z.literal("behind") }),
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
  /** From the daemon, not the engine: the models of Flecten that can see pictures and use tools. */
  z.object({
    type: z.literal("models"),
    items: z.array(
      FlamewakeModelSchema.extend({
        /** Names for the person. */
        providerName: z.string(),
        name: z.string(),
        /** False: the price is unknown or a subscription pays, so the hourly limit cannot count it. */
        priced: z.boolean(),
      }),
    ),
  }),
  /** The person asked for the page, or it has to be seen. */
  z.object({ type: z.literal("show") }),
  /** For the daemon only: Flamewake hands work to another part of Flecten. */
  z.object({ type: z.literal("pass"), id: z.string(), to: z.string(), text: z.string() }),
  /** For the daemon only: ask the chosen model of Flecten. `messages` and `tools` are in the chat completions format. */
  z.object({
    type: z.literal("think"),
    id: z.string(),
    provider: z.string(),
    model: z.string(),
    messages: z.array(FlamewakeMessageSchema),
    tools: z.array(FlamewakeToolSchema),
    effort: z.enum(["none", "low", "high"]),
    max_tokens: z.number().int().positive(),
  }),
  /** For the daemon only: the answer to `think` is not needed any more. */
  z.object({ type: z.literal("unthink"), id: z.string() }),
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
  /** A piece of the answer to `think`: visible text, or a piece of a tool call. Calls count from 0 without gaps. */
  z.object({
    type: z.literal("thought"),
    id: z.string(),
    text: z.string().optional(),
    call: z
      .object({
        index: z.number().int().nonnegative(),
        name: z.string().optional(),
        args: z.string(),
      })
      .optional(),
  }),
  /** The end of the answer. `error` is null when it is complete, `refused` when the provider did not accept the sign-in. */
  z.object({
    type: z.literal("thought_end"),
    id: z.string(),
    error: z.string().nullable(),
    refused: z.boolean(),
    prompt_tokens: z.number(),
    /** 0 when the price is unknown. */
    usd: z.number(),
  }),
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
export type FlamewakeModel = z.infer<typeof FlamewakeModelSchema>;
export type FlamewakeMessage = z.infer<typeof FlamewakeMessageSchema>;
export type FlamewakeNeed = z.infer<typeof FlamewakeNeedSchema>;
export type FlamewakeTell = z.infer<typeof FlamewakeTellSchema>;
export type FlamewakeAsk = z.infer<typeof FlamewakeAskSchema>;
export type FlamewakeDaemonAsk = z.infer<typeof FlamewakeDaemonAskSchema>;
export type FlamewakeStatus = z.infer<typeof FlamewakeStatusSchema>;
