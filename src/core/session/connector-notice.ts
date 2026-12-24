import reasons from "../../../prompts/connector-reasons.json";
import appeared from "../../../prompts/connectors-appeared.md" with { type: "text" };
import gone from "../../../prompts/connectors-gone.md" with { type: "text" };
import off from "../../../prompts/connectors-off.md" with { type: "text" };
import type { SessionId } from "../types";
import type { SessionOptions } from "./options";

// ponytail: what a chat last saw is held in memory, so a change across a restart goes
// unannounced; store it with the run's event when that matters.
const seen = new WeakMap<object, Map<SessionId, ReadonlySet<string>>>();
const troubled = new WeakMap<object, Map<SessionId, string>>();

const fill = (text: string, names: string) =>
  text.trim().replace(text.includes("{{names}}") ? "{{names}}" : "{{servers}}", () => names);

function toolChanges(options: Pick<SessionOptions, "tools">, sessionId: SessionId): string[] {
  if (!options.tools?.deferred) return [];
  const now = new Set(
    options.tools.list().flatMap((tool) => (tool.source === "mcp" ? [tool.name] : [])),
  );
  const chats = seen.get(options) ?? new Map<SessionId, ReadonlySet<string>>();
  seen.set(options, chats);
  const before = chats.get(sessionId);
  chats.set(sessionId, now);
  if (!before) return [];
  return (
    [
      [appeared, [...now].filter((name) => !before.has(name))],
      [gone, [...before].filter((name) => !now.has(name))],
    ] as const
  ).flatMap(([text, names]) => (names.length ? [fill(text, names.sort().join(", "))] : []));
}

/** Said once, and again only when the list of broken servers or a reason changes. */
function trouble(
  options: Pick<SessionOptions, "connectorTrouble">,
  sessionId: SessionId,
): string[] {
  const now = Object.entries(options.connectorTrouble?.() ?? {})
    .map(([server, kind]) => `${server} (${reasons[kind]})`)
    .sort()
    .join(", ");
  const chats = troubled.get(options) ?? new Map<SessionId, string>();
  troubled.set(options, chats);
  const before = chats.get(sessionId);
  chats.set(sessionId, now);
  return now && now !== before ? [fill(off, now)] : [];
}

/** One line for the next message when connector tools came, went or stopped working. */
export function connectorNotice(
  options: Pick<SessionOptions, "tools" | "connectorTrouble">,
  sessionId: SessionId,
): string | undefined {
  const parts = [...toolChanges(options, sessionId), ...trouble(options, sessionId)];
  return parts.length ? parts.join(" ") : undefined;
}
