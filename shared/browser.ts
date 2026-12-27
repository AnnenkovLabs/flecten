import { z } from "zod";

/** `browse` reads and uses sites in Camoufox, `devtools` inspects pages in Chrome. */
export const BROWSER_MODES = ["browse", "devtools"] as const;
export const BrowserModeSchema = z.enum(BROWSER_MODES);
export type BrowserMode = z.infer<typeof BrowserModeSchema>;

const SessionId = z.string().min(1).max(200);
const Site = z.string().min(1).max(253);
const Coordinate = z.number().finite().min(-10_000).max(10_000);

/** All files of one choice stay under this: Playwright takes no more from memory. */
export const FILE_CHOICE_MAX_BYTES = 50 * 1024 * 1024;

export const BrowserPageSchema = z.object({
  id: z.number().int().positive(),
  title: z.string(),
  url: z.string(),
  loading: z.boolean(),
  active: z.boolean(),
});
export type BrowserPage = z.infer<typeof BrowserPageSchema>;

/** What the person is asked for; the card's button is named after it. */
export const HANDOFF_KINDS = [
  "sign-in",
  "code",
  "verification",
  "payment",
  "choice",
  "review",
  "other",
] as const;

export const BrowserHandoffSchema = z.object({
  id: z.string(),
  kind: z.enum(HANDOFF_KINDS),
  /** The agent's request, in the person's language. */
  text: z.string().max(300),
  /** Host of the page that needs the person. */
  site: z.string().max(253),
  pageId: z.number().int(),
  /** The page when the agent asked, as a small JPEG in base64. */
  picture: z.string().max(200_000).optional(),
});
export type BrowserHandoff = z.infer<typeof BrowserHandoffSchema>;

export const BrowserStateSchema = z.object({
  sessionId: SessionId,
  status: z.enum(["installing", "starting", "open", "closed", "failed"]),
  mode: BrowserModeSchema,
  pages: z.array(BrowserPageSchema),
  canGoBack: z.boolean(),
  canGoForward: z.boolean(),
  /** Size of the page in CSS pixels; pointer positions and input use it. */
  viewport: z.object({ width: z.number().int().positive(), height: z.number().int().positive() }),
  /** Who opened it: the pane shows itself only for the agent's first opening in a chat. */
  openedBy: z.enum(["agent", "person"]),
  /** Who acts on the page. `paused`: nobody, while the person draws on a still picture of it. */
  control: z.enum(["agent", "person", "paused"]),
  /** A browser call of the agent is on hold until the person gives control back. */
  agentWaits: z.boolean(),
  /** Name of the profile whose sign-ins it uses; empty for the main one. */
  profile: z.string().max(40),
  /** Whether this browser runs with the person's extensions. */
  extensions: z.boolean(),
  /** The step the agent is on right now. */
  step: z
    .object({
      do: z.string(),
      /** Accessible name of the element or the address, as the page wrote it. */
      subject: z.string().max(200).optional(),
      x: z.number().optional(),
      y: z.number().optional(),
    })
    .optional(),
  /** The agent asks the person to do this on the page. The chat shows it as a card. */
  handoff: BrowserHandoffSchema.optional(),
  /** A file field the person clicked waits for their choice. */
  chooser: z
    .object({
      id: z.string(),
      multiple: z.boolean(),
      /** The `accept` of the field, as the page wrote it. */
      accept: z.string().max(1_000).optional(),
    })
    .optional(),
  /** The page asks for a passkey while the person has control. */
  passkey: z
    .object({
      id: z.string(),
      site: z.string(),
      create: z.boolean(),
      /** Logins of the vault that fit, or, for a new passkey, the ones to add it to. */
      logins: z.array(z.object({ id: z.string(), username: z.string() })).max(50),
    })
    .optional(),
  /** The person signed in with something the vault does not have yet. */
  offerSave: z
    .object({
      id: z.string(),
      site: z.string(),
      username: z.string(),
      /** The vault has this login with another password. */
      update: z.boolean(),
    })
    .optional(),
  install: z
    .object({ name: z.string(), received: z.number().nonnegative(), total: z.number().positive() })
    .optional(),
  error: z.string().optional(),
  /** Path of the last file the person downloaded in this browser. */
  saved: z.string().optional(),
  /** Name of the other computer the browser runs on. */
  computer: z.string().optional(),
});
export type BrowserState = z.infer<typeof BrowserStateSchema>;

/** Positions are CSS pixels of the page, as in `viewport`. */
export const BrowserMarkSchema = z.object({
  kind: z.enum(["pen", "arrow", "box", "text"]),
  colour: z.enum(["red", "blue", "green"]),
  /** pen: the line. arrow: tail and tip. box: two corners. text: its top left corner. */
  points: z
    .array(z.object({ x: z.number().finite(), y: z.number().finite() }))
    .min(1)
    .max(2_000),
  text: z.string().max(2_000).optional(),
});
export type BrowserMark = z.infer<typeof BrowserMarkSchema>;

export const BrowserDrawingSchema = z.object({
  /** The page with the marks on it, as a JPEG in base64. */
  picture: z.string().max(4_000_000),
  marks: z.array(BrowserMarkSchema).max(200),
  /** What the person wants changed, in their words. */
  text: z.string().max(20_000),
});
export type BrowserDrawing = z.infer<typeof BrowserDrawingSchema>;

export const BrowserEventSchema = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("state"), state: BrowserStateSchema }),
  /** A JPEG picture of the active page. Sent only while someone watches, never stored. */
  z.object({
    kind: z.literal("frame"),
    sessionId: SessionId,
    pageId: z.number().int().positive(),
    data: z.string(),
  }),
]);
export type BrowserEvent = z.infer<typeof BrowserEventSchema>;

export const BrowserInputSchema = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("move"), x: Coordinate, y: Coordinate }),
  z.object({
    kind: z.enum(["down", "up"]),
    x: Coordinate,
    y: Coordinate,
    button: z.enum(["left", "right", "middle"]),
    clicks: z.number().int().min(1).max(3),
  }),
  z.object({
    kind: z.literal("wheel"),
    x: Coordinate,
    y: Coordinate,
    dx: z.number().finite(),
    dy: z.number().finite(),
  }),
  /** Playwright key names, with modifiers as in `Control+a`. */
  z.object({ kind: z.literal("key"), key: z.string().min(1).max(64) }),
  z.object({ kind: z.literal("text"), text: z.string().min(1).max(100_000) }),
  /** Ctrl+C and Ctrl+X: the reply holds the text for this computer's clipboard. */
  z.object({ kind: z.enum(["copy", "cut"]) }),
]);
export type BrowserInput = z.infer<typeof BrowserInputSchema>;

/** A profile of a browser installed on this computer. */
export const LoginSourceSchema = z.object({
  id: z.string(),
  browser: z.string(),
  profile: z.string(),
  /** When its sign-ins last changed: two profiles can have the same name. */
  usedAt: z.number().optional(),
  /** `blocked`: that browser lets no other program read them, so only a file works. */
  cookies: z.enum(["ready", "blocked"]),
  passwords: z.enum(["ready", "blocked"]),
});
export type LoginSource = z.infer<typeof LoginSourceSchema>;

export const LoginSiteSchema = z.object({
  site: Site,
  cookies: z.number().int().nonnegative(),
  passwords: z.number().int().nonnegative(),
});
export type LoginSite = z.infer<typeof LoginSiteSchema>;

export const LoginImportResultSchema = z.object({
  sites: z.number().int().nonnegative(),
  cookies: z.number().int().nonnegative(),
  passwords: z.number().int().nonnegative(),
  /** Entries the other browser keeps under a key this program cannot use. */
  unreadable: z.number().int().nonnegative(),
});
export type LoginImportResult = z.infer<typeof LoginImportResultSchema>;

export const BrowserLogEntrySchema = z.object({
  id: z.number().int().positive(),
  at: z.number(),
  /** Console level, or the resource type of a request. */
  kind: z.string(),
  text: z.string(),
  status: z.number().int().optional(),
  method: z.string().optional(),
  ms: z.number().optional(),
  bytes: z.number().optional(),
  failed: z.boolean().optional(),
});
export type BrowserLogEntry = z.infer<typeof BrowserLogEntrySchema>;

const Kinds = z.array(z.enum(["cookies", "passwords"])).min(1);

/** The `browser` command: what the pane asks of the runtime. */
export const BrowserCommandSchema = z.discriminatedUnion("action", [
  z.object({ action: z.literal("state"), sessionId: SessionId }),
  /** Repeated every 10 seconds while the pane is visible; frames stop 30 seconds after the last. */
  z.object({
    action: z.literal("watch"),
    sessionId: SessionId,
    width: z.number().int().min(64).max(4096),
    /** With the width: the page takes the shape of the pane. */
    height: z.number().int().min(64).max(4096),
  }),
  z.object({ action: z.literal("unwatch"), sessionId: SessionId }),
  z.object({
    action: z.literal("open"),
    sessionId: SessionId,
    mode: BrowserModeSchema,
    url: z.string().max(8192).optional(),
    /** Profile id. Absent keeps the one this project used last. */
    profile: z.string().max(200).optional(),
    /** False starts a clean browser, to see whether an extension causes a problem. */
    extensions: z.boolean().optional(),
  }),
  z.object({ action: z.literal("close"), sessionId: SessionId }),
  z.object({
    action: z.literal("navigate"),
    sessionId: SessionId,
    to: z.enum(["url", "back", "forward", "reload", "stop"]),
    url: z.string().max(8192).optional(),
  }),
  z.object({
    action: z.literal("tab"),
    sessionId: SessionId,
    operation: z.enum(["new", "select", "close"]),
    id: z.number().int().positive().optional(),
  }),
  z.object({ action: z.literal("input"), sessionId: SessionId, input: BrowserInputSchema }),
  /** What the person chose for the waiting file field, in pieces in their order, then the end. */
  z.object({
    action: z.literal("files"),
    sessionId: SessionId,
    id: z.string(),
    piece: z
      .object({
        /** Which file of the choice this continues or starts. */
        file: z.number().int().nonnegative(),
        name: z.string().min(1).max(255),
        mimeType: z.string().max(200),
        /** In base64, small enough for one command. */
        data: z.string().max(3_000_000),
      })
      .optional(),
    end: z.enum(["send", "cancel"]).optional(),
  }),
  /** The person takes control, or gives it back to the agent. */
  z.object({
    action: z.literal("control"),
    sessionId: SessionId,
    holder: z.enum(["agent", "person"]),
  }),
  /** The person cannot do what a handoff asks. */
  z.object({ action: z.literal("decline"), sessionId: SessionId, id: z.string() }),
  /** Stops the agent and answers with a sharp still picture to draw on. */
  z.object({ action: z.literal("pause"), sessionId: SessionId }),
  /** Gives control back to the agent, with what the person drew if there is anything. */
  z.object({
    action: z.literal("resume"),
    sessionId: SessionId,
    drawing: BrowserDrawingSchema.optional(),
  }),
  /** Answers the page's passkey request with this login; without one it is refused. */
  z.object({
    action: z.literal("passkey"),
    sessionId: SessionId,
    id: z.string(),
    login: z.string().optional(),
  }),
  z.object({
    action: z.literal("saveLogin"),
    sessionId: SessionId,
    id: z.string(),
    choice: z.enum(["save", "skip", "never"]),
  }),
  z.object({
    action: z.literal("logs"),
    sessionId: SessionId,
    source: z.enum(["console", "network"]),
    after: z.number().int().nonnegative(),
  }),
  z.object({ action: z.literal("logins.sources") }),
  z.object({ action: z.literal("logins.sites"), source: z.string() }),
  z.object({
    action: z.literal("logins.import"),
    source: z.string(),
    sites: z.array(Site).max(20_000),
    kinds: Kinds,
    /** Profile id that gets the sign-ins; absent is the main one. */
    profile: z.string().max(200).optional(),
  }),
  /** Passwords from the CSV file every browser can export. */
  z.object({ action: z.literal("logins.importFile"), text: z.string().max(3_500_000) }),
  z.object({ action: z.literal("logins.list") }),
  z.object({ action: z.literal("logins.remove"), sites: z.array(Site).min(1).max(20_000) }),
  /** The person saw the first offer to import and chose, so it is not shown again. */
  z.object({ action: z.literal("logins.offered") }),
]);
export type BrowserCommand = z.infer<typeof BrowserCommandSchema>;

/** What the command answers; each action fills the field named after what it returns. */
export const BrowserReplySchema = z.object({
  state: BrowserStateSchema.nullable().optional(),
  /** Whether the first offer to import logins still waits for a choice. */
  offerImport: z.boolean().optional(),
  sources: z.array(LoginSourceSchema).optional(),
  sites: z.array(LoginSiteSchema).optional(),
  imported: LoginImportResultSchema.optional(),
  logs: z.array(BrowserLogEntrySchema).optional(),
  /** For a `copy` or `cut` input: the text that was selected on the page. */
  copied: z.string().optional(),
  /** For `pause`: a JPEG in base64 of the viewport. */
  picture: z.string().optional(),
  /**
   * For `resume` when no browser call was on hold: what the marks point at. The window sends
   * it with the drawing as the person's next message.
   */
  marked: z.string().optional(),
});
export type BrowserReply = z.infer<typeof BrowserReplySchema>;
