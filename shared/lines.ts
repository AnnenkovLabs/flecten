import { z } from "zod";
import { LinesActSchema } from "./lines-acts";
import { ModelChoiceSchema } from "./model-choice";

export { LINES_GATE_FAILED } from "./lines-acts";

// Contract of Lines, the teammate: the runtime, its tools and the UI share it.

/** One workspace hosts every line: `<profile>/lines/`, shared files at its root, each line under `<id>/`. */
export const LINES_HOME_DIR = "lines";
/** Memory pages live in the personal Atlas space under `lines/<line id>/`. */
export const LINES_ATLAS_FOLDER = "lines";
/** The line created on first start. */
export const LINES_FIRST_ID = "lines";

/** A line's conversation is the session `line_<id>` in the Lines workspace. */
export function linesSessionId(lineId: string): string {
  return `line_${lineId}`;
}

/** Line ids are lowercase words joined by hyphens, at most 40 characters. */
export const LinesLineIdSchema = z
  .string()
  .regex(/^[a-z0-9]+(?:-[a-z0-9]+)*$/)
  .max(40);

export const LinesTrustSchema = z.enum(["principal", "peer", "relay"]);

/**
 * One open thread: anything still open that matters to the person, including what Lines itself promised.
 * Stored in `<profile>/lines/<line id>/threads.json`; closed threads move to `threads-archive.jsonl` after 7 days.
 */
export const LinesThreadSchema = z.object({
  /** Stable readable id, lowercase words joined by hyphens, e.g. `ship-flecten-0-3`. */
  id: z.string().min(1).max(80),
  title: z.string().min(1).max(140),
  /** Written to the person: the inbox shows it as is while the thread waits on them. Working detail goes in `notes`. */
  description: z.string().max(400),
  /** Working detail: what was checked or done, decisions, open questions, sources. */
  notes: z.string().max(6000).default(""),
  status: z.enum(["todo", "in_progress", "done", "cancelled"]),
  /** Who must move next. `lines` means Lines owes something: the runtime wakes it at `due`. */
  waitingOn: z.enum(["person", "lines", "other"]).nullable(),
  blocked: z.boolean().default(false),
  blockedBy: z.array(z.string()).default([]),
  /** When it is owed, ISO local date or date-time. */
  due: z.string().optional(),
  /** A one-shot wake for Lines to look at this thread again; cleared once it fires. */
  wakeAt: z.string().optional(),
  /** Where the thread came from; `quote` is copied verbatim from that source. */
  source: z.object({
    kind: z.enum(["message", "say", "task", "watch", "atlas", "github"]),
    ref: z.string().max(400),
    quote: z.string().max(1000),
  }),
  task: z.object({ project: z.string(), sessionId: z.string() }).optional(),
  watchId: z.string().optional(),
  /** The line that handed this thread over, when another line started it. */
  handedFrom: z.string().optional(),
  /** The GitHub comment this thread keeps up to date. */
  github: z.object({ commentId: z.number().int().optional() }).optional(),
  createdAt: z.string(),
  updatedAt: z.string(),
});

export const LinesWhenSchema = z.union([
  z.object({ every: z.object({ minutes: z.number().int().min(5).max(10080) }) }),
  z.object({
    daily: z.object({
      /** Local `HH:MM`, or `rest_end` for when the person's learned rest ends that day. */
      time: z.union([z.string().regex(/^([01]\d|2[0-3]):[0-5]\d$/), z.literal("rest_end")]),
      days: z.array(z.number().int().min(0).max(6)).min(1),
    }),
  }),
  /** `task.finished`, `task.failed` or `incident` for this line's tasks, or `plugin:<module>/<event>`. */
  z.object({ event: z.string().min(1).max(120) }),
]);

export const LinesWatchSchema = z.object({
  id: z.string(),
  title: z.string().min(1).max(120),
  instruction: z.string().min(1).max(4000),
  /** What counts as worth reporting. */
  news: z.string().min(1).max(1000),
  /** When to stop watching, in words; the scout reports when it is met. */
  until: z.string().max(500).optional(),
  when: LinesWhenSchema,
  /** A command run before the scout; non-zero exit skips the run. Only the UI may set it. */
  check: z
    .object({
      command: z.string().min(1),
      cwd: z.string().optional(),
      timeoutSeconds: z.number().int().min(1).max(600).optional(),
    })
    .optional(),
  /** Wait while the person is away or inside fixed quiet hours. */
  respectRest: z.boolean().default(true),
  enabled: z.boolean().default(true),
  createdAt: z.string(),
  lastRunAt: z.string().optional(),
  lastResult: z.enum(["reported", "silent", "skipped", "failed"]).optional(),
  /** Consecutive runs without a report; stretches the interval. */
  emptyRuns: z.number().int().nonnegative().default(0),
});

export const LinesTaskSchema = z.object({
  sessionId: z.string(),
  project: z.string(),
  title: z.string(),
  sandboxId: z.string().optional(),
  state: z.enum([
    "queued",
    "running",
    "waiting_approval",
    "waiting_answer",
    "finished",
    "failed",
    "interrupted",
    "stopped",
  ]),
  threadId: z.string().optional(),
  startedAt: z.string(),
  updatedAt: z.string(),
});

export const LinesJournalKindSchema = z.enum([
  "message",
  "task",
  "incident",
  "watch",
  "thread",
  "digest",
  "stale",
  "reconcile",
  "first_run",
  "plugin",
  "action",
  "github",
  "snooze",
]);

/** One background event and what became of it; the person sees this list. */
export const LinesJournalEntrySchema = z.object({
  id: z.string(),
  at: z.string(),
  kind: LinesJournalKindSchema,
  /** Human-readable source, e.g. the watch title or `flecten: Fix auth`. */
  source: z.string(),
  decision: z.enum(["woke", "held", "skipped", "spoke", "silent", "failed"]),
  reason: z.string().max(300),
  act: LinesActSchema.optional(),
  /** What the entry is about, when `source` is not a name the person knows. */
  title: z.string().max(200).optional(),
  /** Words for the person beside the act: how a thread ended, which line took it, what was allowed. */
  note: z.string().max(300).optional(),
  project: z.string().optional(),
  costUsd: z.number().nonnegative().optional(),
  /** The `say` tool call that came out of it, when Lines spoke. */
  toolCallId: z.string().optional(),
  /** The gate's own reason for waking or not, shown under "Why?". */
  gateReason: z.string().max(300).optional(),
  /** The start of what woke the line, shown under "Why?". */
  excerpt: z.string().max(300).optional(),
  /** How to reverse the action this entry records; present only for actions that can be undone. */
  undo: z.object({ op: z.string(), data: z.unknown() }).optional(),
  undone: z.boolean().optional(),
});

/** Something any line waits on the person for, shown in "Waiting for you". */
export const LinesInboxItemSchema = z.object({
  id: z.string(),
  lineId: z.string(),
  kind: z.enum(["approval", "question", "ask", "thread"]),
  title: z.string().max(200),
  detail: z.string().max(2000),
  at: z.string(),
  project: z.string().optional(),
  sessionId: z.string().optional(),
  requestId: z.string().optional(),
  options: z.array(z.string()).optional(),
  /** The title of the task that asks. */
  task: z.string().optional(),
  /** For an approval: the kind of permission, a plain sentence on what it does, and what it risks. */
  action: z.string().optional(),
  explanation: z.string().max(200).optional(),
  risks: z.array(z.object({ id: z.string(), label: z.string().optional() })).optional(),
  cwd: z.string().optional(),
});

/** What the person sends to a line from a mention or a context menu. */
export const LinesContextSchema = z.object({
  kind: z.enum(["selection", "chat", "page", "diff"]),
  project: z.string().optional(),
  sessionId: z.string().optional(),
  path: z.string().optional(),
  title: z.string().max(200).optional(),
  text: z.string().max(20000),
});

/** When a snoozed message comes back: at a time, when the person is back, or when they are at the desktop. */
export const LinesSnoozeUntilSchema = z.union([
  z.object({ at: z.string() }),
  z.object({ back: z.literal(true) }),
  z.object({ desk: z.literal(true) }),
]);

/** The person's GitHub App and the repositories it can see. */
export const LinesGitHubStateSchema = z.object({
  connected: z.boolean(),
  appSlug: z.string().optional(),
  botLogin: z.string().optional(),
  personLogin: z.string().optional(),
  /** Why the last look at GitHub failed. */
  error: z.string().optional(),
  /** Permissions the App still lacks, with the page on GitHub that grants them. */
  needs: z
    .array(
      z.object({
        step: z.enum(["app", "accept"]),
        url: z.string(),
        account: z.string().optional(),
        permissions: z.array(z.object({ name: z.string(), level: z.enum(["read", "write"]) })),
      }),
    )
    .default([]),
  installations: z.array(
    z.object({
      id: z.number().int(),
      account: z.string(),
      repositories: z.array(
        z.object({
          fullName: z.string(),
          lineId: z.string().nullable(),
          project: z.string().nullable(),
        }),
      ),
    }),
  ),
});

/** The person's like or dislike on a message Lines started; appended to `lines/what-lands.md` in Atlas. */
export const LinesFeedbackSchema = z.enum(["like", "dislike"]);

/** Where a person message or activity came from. `browser` is the remote client on a large screen. */
export const LinesDeviceSchema = z.enum(["desktop", "browser", "phone", "plugin"]);
export const LinesInputSchema = z.enum(["text", "voice"]);

/** Stored next to every person message in the `lines` session. */
export const LinesMessageOriginSchema = z.object({
  device: LinesDeviceSchema,
  input: LinesInputSchema,
  /** Share of the characters that came from voice input, 0 to 100. */
  voiceShare: z.number().int().min(0).max(100).optional(),
  /** Plugin channel id (`<module>/<channel>`) when `device` is `plugin`. */
  channel: z.string().optional(),
  /** The plugin's own id of the message, sent only by plugins that can put a reaction on it. */
  reactTo: z.string().max(200).optional(),
});

/**
 * The person's daily rhythm, learned from their activity over the last 28 days.
 * A day's rest is its longest stretch without activity; times are local `HH:MM`.
 */
export const LinesRhythmDaySchema = z.object({
  /** 0 is Sunday. */
  day: z.number().int().min(0).max(6),
  /** Usual start and end of rest on this weekday; null until enough days are seen. */
  restFrom: z.string().nullable(),
  restTo: z.string().nullable(),
  /** Typical deviation of those times, in minutes. */
  spreadMinutes: z.number().int().nonnegative(),
  /** How many of this weekday's last four occurrences had any activity. */
  activeDays: z.number().int().min(0).max(4),
});

export const LinesRhythmSchema = z.object({
  updatedAt: z.string().nullable(),
  /** Days of activity seen; the rhythm counts as learned from 7. */
  daysObserved: z.number().int().nonnegative(),
  days: z.array(LinesRhythmDaySchema).length(7),
  /** False when rest times vary by more than 90 minutes; then live presence decides alone. */
  regular: z.boolean(),
});

export const LinesPresenceSchema = z.object({
  /** active: seen in the last 10 minutes. around: seen today and not in their usual rest. away: resting or gone. */
  state: z.enum(["active", "around", "away"]),
  device: LinesDeviceSchema.nullable(),
  lastActiveAt: z.string().nullable(),
  /** When they usually come back, when away and the rhythm is learned. */
  expectedBackAt: z.string().nullable(),
});

/** Settings shared by every line: the person is one, so are their rest and their attention. */
export const LinesSettingsSchema = z.object({
  enabled: z.boolean().default(true),
  /** Fixed quiet hours; null means learned from the rhythm. */
  quietHours: z.object({ from: z.string(), to: z.string() }).nullable().default(null),
  /** Fixed digest time; null means the digest goes out when they first show up after rest. */
  digestTime: z.string().nullable().default(null),
  /** Lines sees what the person presses and opens in Flecten. Off: nothing is collected. */
  awareness: z.boolean().default(true),
});

export const LinesSettingsPatchSchema = LinesSettingsSchema.partial().strict();

/** Which mascot pictures the line; each shape has its own body and colour. */
export const LinesShapeSchema = z.enum([
  "circle",
  "square",
  "hexagon",
  "diamond",
  "triangle",
  "ring",
  "star",
  "ghost",
]);

/** One line: its own role, scope, memory, threads, watches and models. */
export const LinesLineSchema = z.object({
  id: LinesLineIdSchema,
  name: z.string().min(1).max(40),
  shape: LinesShapeSchema.default("circle"),
  /** The person's own words on what this line is for; goes into its system prompt. */
  role: z.string().max(2000).default(""),
  /** Project paths this line may see and work in; null means all projects. */
  projects: z.array(z.string()).nullable().default(null),
  /** May speak first. On for a new line; the person can turn it off in settings. */
  initiative: z.boolean().default(true),
  /** The chat's model with its reasoning and variant (service tier). Earlier files hold `provider/model`. */
  model: z
    .union([
      ModelChoiceSchema,
      z.string().transform((id) => {
        const [provider = "", ...model] = id.split("/");
        const choice = ModelChoiceSchema.safeParse({ provider, model: model.join("/") });
        return choice.success ? choice.data : null;
      }),
    ])
    .nullable()
    .default(null),
  scoutModel: z.string().nullable().default(null),
  gateModel: z.string().nullable().default(null),
  fallbackModel: z.string().nullable().default(null),
  /** Looks into stuck tasks in its projects. */
  incidents: z.boolean().default(true),
  /** Plugin channels (`<module>/<channel>`) bound to this line. */
  channels: z.array(z.string()).default([]),
  /** Answers on GitHub for the repositories of its projects. */
  github: z.boolean().default(false),
  /** Per repository `owner/name`: whether new issues are triaged, and whether triage notes are posted publicly. */
  githubRepos: z
    .record(z.string(), z.object({ triage: z.boolean(), triagePublic: z.boolean() }))
    .default({}),
  /** The template the line was made from, where the runtime needs to know. */
  template: z.enum(["github"]).optional(),
  createdAt: z.string(),
});

export const LinesLineCreateSchema = LinesLineSchema.pick({
  name: true,
  shape: true,
  role: true,
  projects: true,
}).strict();
export const LinesLinePatchSchema = LinesLineSchema.omit({
  id: true,
  createdAt: true,
  template: true,
})
  .partial()
  .strict();

/** What the UI sees of one line. */
export const LinesLineStateSchema = z.object({
  line: LinesLineSchema,
  sessionId: z.string(),
  /** Stopped by its own pause or by pause all. */
  paused: z.boolean(),
  /** Delivered messages the person has not seen. */
  unread: z.number().int().nonnegative(),
  /**
   * What the picture shows. thinking: its conversation is running. working: a scout or a task it started is running.
   * waiting: something waits on the person (an approval, a question, a thread). blocked: a task it started failed or a watch keeps failing. idle: nothing.
   */
  activity: z.enum(["idle", "thinking", "working", "waiting", "blocked"]),
  /** One short line on what it is doing now, for the tooltip, e.g. "Checking CI on main". */
  doing: z.string().max(120).nullable(),
  tasks: z.array(LinesTaskSchema),
  threads: z.array(LinesThreadSchema),
  watches: z.array(LinesWatchSchema),
  /** Newest first, at most 200. */
  journal: z.array(LinesJournalEntrySchema),
  /** The line's emoji on messages of the person, by message id. */
  reactions: z.record(z.string(), z.string()).default({}),
  digest: z.array(
    z.object({
      at: z.string(),
      source: z.string(),
      text: z.string(),
      act: LinesActSchema.optional(),
    }),
  ),
  proposals: z.array(z.object({ name: z.string(), description: z.string() })),
});

export const LinesStateSchema = z.object({
  settings: LinesSettingsSchema,
  /** Pause all: every line stopped. */
  paused: z.boolean(),
  /** In the order the person arranged them; the first is shown first. */
  lines: z.array(LinesLineStateSchema),
  rhythm: LinesRhythmSchema,
  presence: LinesPresenceSchema,
  /** Everything any line waits on the person for, newest first. */
  inbox: z.array(LinesInboxItemSchema),
  /** Line templates from `prompts/lines/templates/`. */
  templates: z.array(
    z.object({ id: z.string(), name: z.string(), shape: LinesShapeSchema, role: z.string() }),
  ),
  plugins: z.array(
    z.object({
      module: z.string(),
      channels: z.array(z.string()),
      events: z.array(z.string()),
      status: z.enum(["running", "stopped", "failed"]),
    }),
  ),
});

/** Arguments of the `say` tool call, as the UI renders them. */
export const LinesSayArgsSchema = z.object({
  text: z.string().min(1).max(8000),
  /** Thread ids this message delivers on; their wakes are cleared. */
  threads: z.array(z.string()).default([]),
  done: z.boolean().default(false),
});

// One emoji as people type it, skin tones, flags and joined sequences included.
// biome-ignore lint/complexity/useRegexLiterals: a literal with the v flag needs an es2024 target.
const oneEmoji = new RegExp("^\\p{RGI_Emoji}$", "v");

/** Arguments of the `react` tool call. An empty `emoji` takes the reaction back. */
export const LinesReactArgsSchema = z.object({
  emoji: z
    .string()
    .refine((value) => value === "" || oneEmoji.test(value), "Send exactly one emoji."),
  /** The id from the message's `Message id` line; left out for the newest one. */
  message: z.string().optional(),
  done: z.boolean().default(false),
});

/** What the runtime adds to a `say` tool result so the UI can mark the message. */
export const LinesSayResultSchema = z.object({
  delivered: z.boolean(),
  /** True when the turn was not started by the person. */
  proactive: z.boolean(),
  /**
   * Set when the message was held for the digest instead of shown. The journal outlives the
   * reasons, so one that no longer exists reads as none instead of stopping every line.
   */
  held: z.enum(["away", "quiet_hours", "initiative_off", "paused"]).optional().catch(undefined),
  feedback: LinesFeedbackSchema.optional(),
});

export type LinesTrust = z.infer<typeof LinesTrustSchema>;
export type LinesThread = z.infer<typeof LinesThreadSchema>;
export type LinesWhen = z.infer<typeof LinesWhenSchema>;
export type LinesWatch = z.infer<typeof LinesWatchSchema>;
export type LinesTask = z.infer<typeof LinesTaskSchema>;
export type LinesJournalEntry = z.infer<typeof LinesJournalEntrySchema>;
export type LinesFeedback = z.infer<typeof LinesFeedbackSchema>;
export type LinesDevice = z.infer<typeof LinesDeviceSchema>;
export type LinesMessageOrigin = z.infer<typeof LinesMessageOriginSchema>;
export type LinesRhythm = z.infer<typeof LinesRhythmSchema>;
export type LinesPresence = z.infer<typeof LinesPresenceSchema>;
export type LinesSettings = z.infer<typeof LinesSettingsSchema>;
export type LinesLine = z.infer<typeof LinesLineSchema>;
export type LinesLineState = z.infer<typeof LinesLineStateSchema>;
export type LinesState = z.infer<typeof LinesStateSchema>;
export type LinesInboxItem = z.infer<typeof LinesInboxItemSchema>;
export type LinesContext = z.infer<typeof LinesContextSchema>;
export type LinesSnoozeUntil = z.infer<typeof LinesSnoozeUntilSchema>;
export type LinesGitHubState = z.infer<typeof LinesGitHubStateSchema>;
export type LinesSayArgs = z.infer<typeof LinesSayArgsSchema>;
export type LinesReactArgs = z.infer<typeof LinesReactArgsSchema>;
export type LinesSayResult = z.infer<typeof LinesSayResultSchema>;
