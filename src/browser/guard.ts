import type { BrowserDrawing } from "../../shared/browser";
import type { ToolResult } from "../core/types";
import { changes, header } from "./calls";
import { HOLD_MS } from "./control";
import { hostOfUrl } from "./logins/sites";
import { maskWritten, passwordForms } from "./mask";
import type { PrivateData } from "./private-data";
import type { BrowserSession, Drawn } from "./session";

/**
 * Around every browser tool: one call at a time per chat, on hold while the person has control,
 * shown to the person as a step, and cleaned of passwords before the model reads it.
 */

/** What a tool's deadline has to allow on top of its own work. */
export const HOLD_ALLOWANCE_MS = HOLD_MS + 60_000;

export interface GuardedCall {
  sessionId: string;
  tool: string;
  args: unknown;
  signal: AbortSignal;
  /** Shows that a call on hold is not stuck. */
  alive(): void;
  /** Where the call may write full values, and the file it was asked to write. */
  folder: string;
  saveTo?: string | undefined;
  /** Adds a picture to a result, as the chat's model can take it. */
  show(result: ToolResult, picture: Uint8Array): Promise<ToolResult>;
}

/** Tools that only look or end still run after a hold. Others are not run. */
const LOOKS = new Set([
  "browser_open",
  "browser_close",
  "browser_look",
  "browser_read",
  "browser_shot",
  "browser_console",
  "browser_network",
  "browser_styles",
  "browser_audit",
  "browser_memory",
  "browser_history",
]);
/** These show the page themselves, so a hold before them needs no list of changes. */
const SHOWS_PAGE = new Set(["browser_open", "browser_look", "browser_read"]);

interface Held {
  since: number;
  from: string;
  timedOut: boolean;
}

interface Source {
  session(sessionId: string): BrowserSession | undefined;
  secrets(sessionId: string): ReadonlySet<string>;
  privacy: Pick<PrivateData, "hide">;
}

const field = (value: unknown, name: string): unknown =>
  value !== null && typeof value === "object"
    ? (value as Record<string, unknown>)[name]
    : undefined;

function duration(ms: number): string {
  const seconds = Math.max(1, Math.round(ms / 1000));
  if (seconds < 60) return `${seconds} seconds`;
  return `${Math.floor(seconds / 60)} min ${seconds % 60} s`;
}

function timedOut(): ToolResult {
  return {
    ok: false,
    output: "",
    error:
      "The person still has control of the browser after 30 minutes. Do other work, or finish and say what is left.",
  };
}

const lines = (...parts: (string | undefined)[]) => parts.filter(Boolean).join("\n");

/** The person's words are theirs, so they stand with the notice; element names are page data. */
function words({ text, marks }: BrowserDrawing): string {
  const notes = marks.flatMap((mark, index) =>
    mark.text ? [`At mark ${index + 1}: ${JSON.stringify(mark.text)}`] : [],
  );
  const said = text.trim() ? `The person wrote: ${JSON.stringify(text.trim())}` : "";
  return lines(said, ...notes);
}

function withDrawing(result: ToolResult, { drawing, marked }: Drawn): ToolResult {
  return {
    ...result,
    output: lines(result.output, marked && `Marked on the page:\n${marked}`),
    notice: lines(
      result.notice,
      "The person drew on a picture of the page; it is attached.",
      words(drawing),
    ),
  };
}

export class Guard {
  readonly #queues = new Map<string, Promise<unknown>>();

  constructor(private readonly source: Source) {}

  async run(call: GuardedCall, work: () => Promise<ToolResult>): Promise<ToolResult> {
    const run = (this.#queues.get(call.sessionId) ?? Promise.resolve())
      .catch(() => undefined)
      .then(() => {
        call.signal.throwIfAborted();
        return this.#guarded(call, work);
      });
    this.#queues.set(call.sessionId, run);
    try {
      return await run;
    } finally {
      if (this.#queues.get(call.sessionId) === run) this.#queues.delete(call.sessionId);
    }
  }

  async #guarded(call: GuardedCall, work: () => Promise<ToolResult>): Promise<ToolResult> {
    const before = await this.#hold(call);
    if (before?.timedOut) return timedOut();
    const steps = field(call.args, "steps");
    const total = Array.isArray(steps) ? steps.length : 0;
    const looks =
      LOOKS.has(call.tool) ||
      (call.tool === "browser_tabs" && field(call.args, "operation") === "list");
    if (before && !looks) {
      const report = await this.#report(call.sessionId, before, true);
      const lost = total ? ` None of your ${total} steps ran.` : "";
      return this.#finish(call, {
        ok: true,
        output: report.page,
        notice: `${report.note} Your call was not run.${lost} Go on from the page as it is now.`,
        provenance: report.provenance,
      });
    }
    let result = await this.#work(call, work);
    const taken = field(result.data, "taken");
    if (typeof taken === "number") result = await this.#afterTaken(call, result, taken, total);
    else if (before) {
      const report = await this.#report(call.sessionId, before, !SHOWS_PAGE.has(call.tool));
      result = {
        ...result,
        output: [report.page, result.output].filter(Boolean).join("\n\n"),
        notice: lines(report.note, result.notice),
        provenance: result.provenance ?? report.provenance,
      };
    }
    return this.#finish(call, result);
  }

  /** Cleaned, then with the picture of the drawing that ended a hold. */
  async #finish(call: GuardedCall, result: ToolResult): Promise<ToolResult> {
    const drawn = this.source.session(call.sessionId)?.takeDrawing();
    if (!drawn) return this.#clean(call, result);
    const shown = await this.#clean(call, withDrawing(result, drawn));
    return call.show(shown, Buffer.from(drawn.drawing.picture, "base64"));
  }

  async #work(call: GuardedCall, work: () => Promise<ToolResult>): Promise<ToolResult> {
    const since = Date.now();
    this.#step(call);
    try {
      return await work();
    } finally {
      this.#step(call, true);
      // Also when the call failed: whatever it wrote is cleaned.
      const forms = passwordForms(this.source.secrets(call.sessionId));
      if (forms.length) await maskWritten(forms, { file: call.saveTo, folder: call.folder, since });
    }
  }

  /** `browser_act` stopped because the person took control: wait, then say what happened. */
  async #afterTaken(
    call: GuardedCall,
    result: ToolResult,
    done: number,
    total: number,
  ): Promise<ToolResult> {
    const held = await this.#hold(call);
    if (held?.timedOut)
      return { ...timedOut(), ...(result.notice ? { notice: result.notice } : {}) };
    // Control may be back already, before this looked.
    const since = held ?? { since: Date.now(), from: "", timedOut: false };
    const report = await this.#report(call.sessionId, since, true);
    const rest = done + 1 === total ? `step ${total} was` : `steps ${done + 1} to ${total} were`;
    return {
      ok: true,
      output: report.page,
      notice: lines(
        result.notice,
        `${report.note} Your call stopped after step ${done} of ${total}; ${rest} not done.`,
      ),
      provenance: report.provenance,
      data: result.data,
    };
  }

  /** Waits while the person has control; says since when if it had to. */
  async #hold(call: GuardedCall): Promise<Held | undefined> {
    let held: Held | undefined;
    for (;;) {
      const control = this.source.session(call.sessionId)?.control;
      if (!control || control.holder === "agent") return held;
      held ??= { since: control.since, from: control.from, timedOut: false };
      if ((await control.wait(call.signal, call.alive)) === "timeout")
        return { ...held, timedOut: true };
    }
  }

  async #report(sessionId: string, held: Held, withChanges: boolean) {
    const note = `The person had control of the browser for ${duration(Date.now() - held.since)}.`;
    const session = this.source.session(sessionId);
    const tab = session?.status === "open" ? session.active() : undefined;
    if (!session || !tab) {
      const provenance = { source: "web" as const, ref: held.from };
      return { note: `${note} The browser was closed.`, page: "", provenance };
    }
    const to = tab.page.url();
    let page =
      held.from && held.from !== to
        ? `Address before: ${held.from}\nAddress now: ${to}`
        : header(tab);
    if (withChanges) {
      tab.title = await tab.page.title().catch(() => tab.title);
      const changed = await changes({ session, tab }, tab.seen, { url: to, title: tab.title });
      page = `${page}\n\n${changed.text}`;
    }
    return { note, page, provenance: { source: "web" as const, ref: to } };
  }

  /** What the person sees the agent doing; `browser_act` then names each of its steps. */
  #step(call: GuardedCall, over = false): void {
    const session = this.source.session(call.sessionId);
    if (!session) return;
    const url = field(call.args, "url");
    session.step = over
      ? undefined
      : {
          do: call.tool.slice("browser_".length),
          ...(typeof url === "string" ? { subject: url.slice(0, 200) } : {}),
        };
    session.publish();
  }

  /** The person's values become placeholders before the model reads the page. */
  async #clean(call: GuardedCall, result: ToolResult): Promise<ToolResult> {
    const url = this.source.session(call.sessionId)?.active()?.url ?? "";
    const at = { host: hostOfUrl(url) };
    const { data, attachments, ...said } = result;
    const note = field(data, "note");
    return {
      ...(await this.source.privacy.hide(said, at)),
      ...(attachments ? { attachments } : {}),
      // Names of loaded tools stay as they are; only the page text in them is cleaned.
      ...(data === undefined
        ? {}
        : {
            data:
              typeof note === "string"
                ? { ...(data as object), note: await this.source.privacy.hide(note, at) }
                : data,
          }),
    };
  }
}
