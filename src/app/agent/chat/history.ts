import type { SessionSummary } from "../../../core/services/storage";
import type { Event, Usage } from "../../../core/types";
import { isUserMessage } from "../../../store/events/branches";
import type { ToolContext } from "../../../tools/types";
import { redact } from "../../../util/redact";
import type { AgentHost } from "../host";

/** The chat the user sees, also when the caller is its Worker or a subagent. */
export const callingChat = (context: ToolContext) => context.approvalSessionId ?? context.sessionId;

export async function chats(host: AgentHost): Promise<SessionSummary[]> {
  return ((await host.command("sessions.list")) as { sessions: SessionSummary[] }).sessions;
}

export async function chatEvents(host: AgentHost, id: string): Promise<Event[]> {
  return ((await host.command("sessions.get", { id })) as { events: Event[] }).events;
}

export interface Line {
  who: "user" | "reply";
  /** Number of the user message this line is, or answers. */
  message: number;
  text: string;
}

export function conversation(events: readonly Event[]): Line[] {
  const lines: Line[] = [];
  let message = 0;
  for (const event of events) {
    if (isUserMessage(event)) {
      message += 1;
      const text =
        event.type === "session.started"
          ? event.prompt
          : event.type === "steer.applied"
            ? event.text
            : "";
      lines.push({ who: "user", message, text });
    } else if (event.type === "message.finished") {
      const text = event.display?.text ?? event.text;
      if (text.trim()) lines.push({ who: "reply", message, text });
    }
  }
  return lines;
}

const BEFORE = 80;
const AFTER = 160;

/** Lines that hold the query, newest first, each cut around the hit. */
export function hits(lines: readonly Line[], query: string) {
  const needle = query.toLocaleLowerCase();
  return lines.toReversed().flatMap((line) => {
    const at = line.text.toLocaleLowerCase().indexOf(needle);
    if (at < 0) return [];
    const start = Math.max(0, at - BEFORE);
    const end = at + needle.length + AFTER;
    // Redacted before the cut, so a secret cannot survive as a fragment.
    const safe = redact(line.text);
    const excerpt = safe.slice(start, end).replaceAll("\n", " ").trim();
    return [{ ...line, excerpt: `${start ? "…" : ""}${excerpt}${end < safe.length ? "…" : ""}` }];
  });
}

export interface Choice {
  provider: string;
  model: string;
  reasoning?: string | undefined;
}

export interface Spent {
  choice: Choice | undefined;
  /** Tokens by `provider/model`. */
  models: Map<string, { provider: string; model: string; usage: Usage }>;
  unreported: number;
  context: Extract<Event, { type: "context.usage" }> | undefined;
  compactions: number;
}

/** What one walk over a journal says about the model, the tokens and the context of a chat. */
export function spent(events: readonly Event[]): Spent {
  const result: Spent = {
    choice: undefined,
    models: new Map(),
    unreported: 0,
    context: undefined,
    compactions: 0,
  };
  let worker: Choice | undefined;
  const walk = (event: Event, inWorker: boolean) => {
    if (event.type === "worker.event") return walk(event.event, true);
    if (event.type === "model.selected" || event.type === "session.started") {
      const choice = { provider: event.provider, model: event.model };
      const reasoning = event.type === "model.selected" ? event.reasoning : undefined;
      if (inWorker) worker = choice;
      else if (event.type === "model.selected" || event.role !== "worker")
        result.choice = { ...choice, ...(reasoning ? { reasoning } : {}) };
    } else if (event.type === "usage") {
      const current = inWorker ? worker : result.choice;
      const provider = event.provider ?? current?.provider ?? "unknown";
      const model = event.model ?? current?.model ?? "unknown";
      const key = `${provider}/${model}`;
      const total = result.models.get(key)?.usage ?? { input: 0, output: 0, cached: 0 };
      result.models.set(key, {
        provider,
        model,
        usage: {
          input: total.input + event.usage.input,
          output: total.output + event.usage.output,
          cached: total.cached + event.usage.cached,
          cacheWrite: (total.cacheWrite ?? 0) + (event.usage.cacheWrite ?? 0),
        },
      });
    } else if (event.type === "usage.unavailable") result.unreported += 1;
    else if (event.type === "context.usage" && !inWorker) result.context = event;
    else if (event.type === "context.compacted" && !inWorker) result.compactions += 1;
  };
  for (const event of events) walk(event, false);
  return result;
}
