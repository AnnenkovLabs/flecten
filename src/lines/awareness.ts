import recent from "../../prompts/lines/recent-actions.md" with { type: "text" };
import type { LinesDevice } from "../../shared/lines";
import type { LinesAction, LinesActionBatch } from "../../shared/lines-activity";
import { redact } from "../util/redact";
import { minute } from "./files";
import { render } from "./memory";
import type { LinesRuntime } from "./runtime";

const KEPT = 200;
const SHOWN = 15;
const ERROR_KEY = "error:";

const oneLine = (text: string) => redact(text).split(/\s+/).join(" ").trim();

/** What the person did in Flecten, per device, in memory only. */
export class Awareness {
  private devices = new Map<LinesDevice, LinesAction[]>();

  add({ device, now, actions }: LinesActionBatch) {
    const skew = Date.now() - now;
    const all = [
      ...(this.devices.get(device) ?? []),
      ...actions.map((action) => ({ ...action, at: action.at + skew })),
    ];
    this.devices.set(device, all.slice(-KEPT));
  }

  /** The block for a message or a wake: the last things after `since`, or nothing. */
  block(device: LinesDevice, since: number, now = Date.now()) {
    const actions = (this.devices.get(device) ?? []).filter((a) => a.at > since).slice(-SHOWN);
    if (!actions.length) return undefined;
    return render(recent, { events: actions.map((a) => describe(a, now)).join("\n") });
  }

  clear() {
    this.devices.clear();
  }
}

function age(ms: number) {
  const seconds = Math.max(0, Math.round(ms / 1000));
  if (seconds < 90) return `${seconds} s ago`;
  const minutes = Math.round(seconds / 60);
  return minutes < 90 ? `${minutes} min ago` : `${Math.round(minutes / 60)} h ago`;
}

function describe(action: LinesAction, now: number) {
  const { kind, screen, region, role, state, disabled } = action;
  const name = oneLine(action.name);
  const after = state ? `, now ${oneLine(state)}` : "";
  const what = {
    press: `pressed ${disabled ? "the disabled " : ""}${role ?? "control"} "${name}"${after}`,
    open: `opened ${name}`,
    error: `saw an error: "${name}"`,
    run: `a run ${name}`,
  }[kind];
  const where = [screen, region]
    .filter(Boolean)
    .map((part) => oneLine(part ?? ""))
    .join(" > ");
  return `- ${age(now - action.at)}, ${where}: ${what}`;
}

/** An error the person was shown may be worth a word, through the gate and the usual rules. */
export async function wakeOnError(home: LinesRuntime, device: LinesDevice, error: LinesAction) {
  const { sessionId, project } = error;
  // A line's own chat and tasks report their failures themselves.
  if (
    sessionId &&
    home.lines.some(
      ({ book }) =>
        book.sessionId === sessionId || book.tasks.some((t) => t.sessionId === sessionId),
    )
  )
    return;
  const text = oneLine(error.name);
  const now = Date.now();
  const tail = `\n${text}`;
  const told = home.lines.some(({ book }) =>
    book.journal.some(
      (e) =>
        e.dedupeKey?.startsWith(ERROR_KEY) &&
        e.dedupeKey.endsWith(tail) &&
        now - Date.parse(e.at) < 60 * minute,
    ),
  );
  if (told) return;
  const line =
    home.lines.find((l) => project && l.book.line.projects?.includes(project)) ?? home.first;
  await line.event({
    kind: "incident",
    source: "Flecten",
    reason: "error shown",
    trust: "relay",
    dedupeKey: ERROR_KEY + now + tail,
    ...(project ? { project } : {}),
    body: [
      `Error shown to the person: ${text}`,
      home.awareness.block(device, now - 10 * minute, now),
    ]
      .filter(Boolean)
      .join("\n\n"),
  });
}
