import type { Response } from "playwright-core";
import { runSteps, settle } from "./actions";
import { pageFunction } from "./devtools/format";
import { fillLogin, type LoginOptions } from "./fill-login";
import { VIEWPORT } from "./launch";
import { type OutlineLine, outlineChanges, renderOutline } from "./outline";
import pageReader from "./page-text.js" with { type: "text" };
import type { BrowserSession } from "./session";
import type { Step } from "./steps";
import type { SessionTab } from "./tab";
import type { StepReply } from "./types";
import type { Vault } from "./vault";

/** What each tool does on the browser of a chat. Arguments and replies are plain data. */

const NAVIGATE_MS = 30_000;
const SHOT_HEIGHT = 8_000;

export interface CallArgs {
  go: { url?: string | undefined; to?: "back" | "forward" | "reload" | undefined };
  look: { find?: string | undefined; ref?: string | undefined; all?: boolean | undefined };
  /** `whole` also reads what stands around the main part of the page. */
  read: { ref?: string | undefined; whole?: boolean | undefined };
  act: { steps: Step[] };
  tabs: {
    operation: "list" | "new" | "select" | "close";
    id?: number | undefined;
    url?: string | undefined;
  };
  shot: { ref?: string | undefined; full?: boolean | undefined };
  login: LoginOptions & { passkey?: boolean | undefined };
}
export type CallName = keyof CallArgs;

/** `text` is what the page says; `notes` are lines of Flecten itself. */
export interface CallReply extends StepReply {
  url: string;
  notes: string[];
  /** Why it failed, in one line of Flecten. */
  error?: string;
  /** `act` only: how each request to the person ended. */
  handoffs?: Handoff[];
  /** `act` only: the person took control after this many steps. */
  taken?: number;
  /** `read` only: the page and its frames as Markdown; `partial` is the main part alone. */
  texts?: { url: string; text: string; partial: boolean }[];
}

/** Kept in the tool result, so that an old chat can show the outcome without the picture. */
export interface Handoff {
  kind: NonNullable<Step["ask"]>;
  site: string;
  outcome: "done" | "declined" | "timeout";
}

const OUTCOMES = { given: "done", declined: "declined", closed: "declined" } as const;

export interface CallContext {
  session: BrowserSession;
  tab: SessionTab;
  vault: Vault;
  /** The request of the core it works for. */
  call: number;
  signal: AbortSignal;
  /** Shows that a call on hold is not stuck. */
  alive(): void;
}

function reply(tab: SessionTab, text: string, more: Partial<CallReply> = {}): CallReply {
  return { ok: true, text, url: tab.url || tab.page.url(), notes: [], ...more };
}

export const header = (tab: SessionTab) =>
  `Address: ${tab.page.url()}\nTitle: ${tab.title || "(none)"}`;

/** A new snapshot of the tab, kept as what the model has seen. */
export async function lookAt(
  tab: SessionTab,
  options: { find?: string | undefined; ref?: string | undefined; limit?: number } = {},
): Promise<string> {
  if (tab.dialog) return `${tab.dialogText()} Answer it with a \`dialog\` step.`;
  tab.title = await tab.page.title().catch(() => tab.title);
  tab.seen = await tab.outline();
  return `${header(tab)}\n\n${renderOutline(tab.seen, options)}`;
}

export async function navigate(
  tab: SessionTab,
  args: CallArgs["go"],
  signal: AbortSignal,
): Promise<{ note?: string; error?: string }> {
  const options = { waitUntil: "domcontentloaded" as const, timeout: NAVIGATE_MS };
  let response: Response | null = null;
  const dialog = tab.dialogOpens();
  try {
    if (tab.dialog) {
      await tab.dialog.dismiss().catch(() => undefined);
      tab.dialog = undefined;
    }
    let going: Promise<Response | null> = Promise.resolve(null);
    if (args.url) going = tab.page.goto(args.url, options);
    else if (args.to === "reload") going = tab.page.reload(options);
    else if (args.to) {
      tab.moving = args.to;
      going = args.to === "back" ? tab.page.goBack(options) : tab.page.goForward(options);
    }
    going.catch(() => undefined);
    // A dialog during the load holds the page until it is answered.
    response = await Promise.race([going, dialog.opened.then(() => null)]);
  } catch (error) {
    signal.throwIfAborted();
    const reason = (error instanceof Error ? error.message : String(error)).split("\n")[0] ?? "";
    return { error: `The page did not open. ${reason}` };
  } finally {
    dialog.stop();
    tab.moving = undefined;
  }
  await settle(tab, signal);
  const status = response?.status() ?? 0;
  return status >= 400 ? { note: `The server answered ${status}.` } : {};
}

async function go(context: CallContext, args: CallArgs["go"]): Promise<CallReply> {
  const { tab, signal } = context;
  const moved = await navigate(tab, args, signal);
  const page = await lookAt(tab);
  return reply(tab, moved.error ? `${moved.error}\n\n${page}` : page, {
    ok: !moved.error,
    notes: moved.note ? [moved.note] : [],
    ...(moved.error ? { error: "The navigation failed." } : {}),
  });
}

/** What an action changed: a new address or title, then the changed lines. */
export async function changes(
  context: { session: BrowserSession; tab: SessionTab },
  before: OutlineLine[],
  start: { url: string; title: string },
): Promise<{ text: string; changed: boolean }> {
  const { session, tab } = context;
  const active = session.active() ?? tab;
  if (active !== tab) return { text: await lookAt(active), changed: true };
  if (tab.dialog)
    return { text: `${tab.dialogText()} Answer it with a \`dialog\` step.`, changed: true };
  tab.title = await tab.page.title().catch(() => tab.title);
  tab.seen = await tab.outline();
  const moved = tab.page.url() !== start.url || tab.title !== start.title;
  const lines = outlineChanges(before, tab.seen);
  const text = [moved ? header(tab) : "", lines].filter(Boolean).join("\n\n");
  return { text: text || "Nothing changed on the page.", changed: Boolean(text) };
}

async function act(context: CallContext, { steps }: CallArgs["act"]): Promise<CallReply> {
  const { session, tab, signal } = context;
  const before = tab.dialog ? tab.seen : await tab.outline();
  const start = { url: tab.page.url(), title: tab.title };
  const since = Date.now();
  const handoffs: Handoff[] = [];
  const asked = () => (handoffs.length ? { handoffs } : {});
  const run = await runSteps(
    {
      tab,
      signal,
      report: (step) => {
        session.step = step;
        session.publish();
      },
      handoff: async (kind, text) => {
        const { site, released } = await session.ask(kind, text, signal, context.alive);
        const outcome = released === "timeout" ? "timeout" : OUTCOMES[released];
        handoffs.push({ kind, site, outcome });
        return released;
      },
      taken: () => session.control.holder !== "agent",
      asks: () => session.passkeys.notice(),
      onTake: (listener) => session.control.onTake(listener),
    },
    steps,
  );
  // The person has the page now; what happened is told once they give it back.
  if (run.taken)
    return reply(tab, "", {
      taken: run.done,
      ...asked(),
      notes: [`Done: ${run.done} of ${steps.length} steps.`, ...run.notes],
    });
  const after = await changes(context, before, start);
  const faults = tab.faultsSince(since);
  const notes = [
    `Done: ${run.done} of ${steps.length} steps.`,
    ...run.notes,
    ...(faults ? [faults] : []),
  ];
  // Waiting and asking the person are not attempts at changing the page.
  const tried = steps
    .filter((step) => step.do !== "wait" && step.do !== "handoff")
    .map((step) => JSON.stringify(step));
  if (after.changed) session.idle.clear();
  else {
    if (tried.some((step) => session.idle.has(step)))
      notes.push("This exact step already changed nothing. Take another route.");
    for (const step of tried) session.idle.add(step);
  }
  const { failure } = run;
  const active = session.active() ?? tab;
  if (!failure) return reply(active, after.text, { notes, ...asked() });
  const at = `Step ${failure.index + 1} (${failure.step.do}${failure.step.ref ? ` ${failure.step.ref}` : ""})`;
  return reply(active, `${at}: ${failure.explanation}\n\n${after.text}`, {
    ok: false,
    notes,
    ...asked(),
    error: `${at} of ${steps.length} failed; the later steps did not run.`,
  });
}

async function tabs(context: CallContext, args: CallArgs["tabs"]): Promise<CallReply> {
  const { session, signal } = context;
  if (args.operation === "new") {
    const tab = await session.newTab();
    const moved = args.url ? await navigate(tab, { url: args.url }, signal) : {};
    const page = await lookAt(tab);
    return reply(tab, moved.error ? `${moved.error}\n\n${page}` : page, {
      ok: !moved.error,
      notes: moved.note ? [moved.note] : [],
      ...(moved.error ? { error: "The navigation failed." } : {}),
    });
  }
  if (args.operation === "select") {
    const tab = session.select(args.id ?? 0);
    return reply(tab, await lookAt(tab));
  }
  if (args.operation === "close") await session.closeTab(args.id ?? session.active()?.id ?? 0);
  const active = await session.tab();
  const list = session
    .state()
    .pages.map(
      (page) =>
        `- tab ${page.id}${page.active ? " (active)" : ""}: ${page.title || "(no title)"} ${page.url}`,
    );
  return reply(active, list.join("\n"));
}

async function shot(context: CallContext, args: CallArgs["shot"]): Promise<CallReply> {
  const { tab } = context;
  if (tab.dialog)
    return reply(tab, tab.dialogText(), {
      ok: false,
      error: "A dialog is open. Answer it first.",
    });
  const options = { type: "jpeg" as const, quality: 75, timeout: 15_000 };
  let bytes: Buffer;
  const view = tab.page.viewportSize() ?? VIEWPORT;
  let size = `${view.width}x${view.height}`;
  if (args.ref) {
    if (!(await tab.locator(args.ref).count()))
      return reply(tab, "", {
        ok: false,
        error: `There is no ${args.ref} on the page. Call browser_look for the refs.`,
      });
    bytes = await tab.locator(args.ref).screenshot(options);
    size = args.ref;
  } else if (args.full) {
    const full = Number(await tab.page.evaluate("document.documentElement.scrollHeight"));
    const height = Math.max(view.height, Math.min(full, SHOT_HEIGHT));
    size = `${view.width}x${height}${full > height ? ` of ${full} high` : ""}`;
    bytes = await tab.page.screenshot({
      ...options,
      fullPage: true,
      clip: { x: 0, y: 0, width: view.width, height },
    });
  } else bytes = await tab.page.screenshot(options);
  return reply(tab, header(tab), {
    notes: [`Picture: ${size}. A \`point\` step clicks at pixels of the visible page.`],
    images: [{ bytes, mimeType: "image/jpeg" }],
  });
}

async function login(context: CallContext, args: CallArgs["login"]): Promise<CallReply> {
  const { session, tab, vault, call, signal } = context;
  if (tab.dialog)
    return reply(tab, tab.dialogText(), {
      ok: false,
      error: "A dialog is open. Answer it first.",
    });
  const before = await tab.outline();
  const start = { url: tab.page.url(), title: tab.title };
  const filled = args.passkey
    ? await session.passkeys.answer(call, () => settle(tab, signal))
    : await fillLogin(tab, args, { vault, call, profile: session.profile, signal });
  const after = await changes(context, before, start);
  return reply(tab, after.text, {
    ok: filled.ok,
    notes: [filled.note],
    ...(filled.ok ? {} : { error: "The login was not filled." }),
  });
}

type PageText = { text: string; partial: boolean };
type ReadOptions = { site: string; whole?: boolean | undefined };
// The formatter ends the file with a semicolon, and a function to evaluate has none.
const READER = pageReader.slice(0, pageReader.lastIndexOf(";"));
/** The same reader for one element and, without one, for a whole document. */
const readPart = pageFunction(READER) as unknown as (e: unknown, o: ReadOptions) => PageText;
const readFrame = pageFunction(`(options) => (${READER})(null, options)`) as unknown as (
  options: ReadOptions,
) => PageText;
const originOf = (url: string) => (url.startsWith("http") ? new URL(url).origin : "");

async function read(context: CallContext, { ref, whole }: CallArgs["read"]): Promise<CallReply> {
  const { tab } = context;
  if (tab.dialog)
    return reply(tab, tab.dialogText(), {
      ok: false,
      error: "A dialog is open. Answer it first.",
    });
  tab.title = await tab.page.title().catch(() => tab.title);
  const site = originOf(tab.page.url());
  if (ref) {
    if (!(await tab.locator(ref).count()))
      return reply(tab, "", {
        ok: false,
        error: `There is no ${ref} on the page. Call browser_look for the refs.`,
      });
    const part = await tab.locator(ref).evaluate(readPart, { site });
    return reply(tab, header(tab), { texts: [{ url: tab.page.url(), ...part }] });
  }
  // Every frame: the core cuts the text into parts, and empty ones must not take places.
  const frames = await Promise.all(
    tab.page.frames().map(async (frame) => {
      const read = frame.evaluate(readFrame, { site, whole });
      // A frame may be gone or closed to scripts; the page itself has to be readable.
      const own = frame === tab.page.mainFrame();
      const part = own ? await read : await read.catch(() => ({ text: "", partial: false }));
      return { url: frame.url(), ...part };
    }),
  );
  return reply(tab, header(tab), { texts: frames.filter((frame) => frame.text) });
}

export async function runCall<Name extends CallName>(
  context: CallContext,
  name: Name,
  args: CallArgs[Name],
): Promise<CallReply> {
  const calls: {
    [K in CallName]: (context: CallContext, args: CallArgs[K]) => Promise<CallReply>;
  } = {
    go,
    look: async ({ tab }, { find, ref, all }) =>
      reply(tab, await lookAt(tab, { find, ref, ...(all ? { limit: 40_000 } : {}) })),
    read,
    act,
    tabs,
    shot,
    login,
  };
  return calls[name](context, args);
}
