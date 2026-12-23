import appeared from "../../../prompts/connectors-appeared.md" with { type: "text" };
import gone from "../../../prompts/connectors-gone.md" with { type: "text" };
import type { SessionId } from "../types";
import type { SessionOptions } from "./options";

// ponytail: what a chat last saw is held in memory, so a change across a restart goes
// unannounced; store it with the run's event when that matters.
const seen = new WeakMap<object, Map<SessionId, ReadonlySet<string>>>();

/** One line for the next message when connector tools came or went in the middle of a chat. */
export function connectorNotice(
  options: Pick<SessionOptions, "tools">,
  sessionId: SessionId,
): string | undefined {
  if (!options.tools?.deferred) return undefined;
  const now = new Set(
    options.tools.list().flatMap((tool) => (tool.source === "mcp" ? [tool.name] : [])),
  );
  const chats = seen.get(options) ?? new Map<SessionId, ReadonlySet<string>>();
  seen.set(options, chats);
  const before = chats.get(sessionId);
  chats.set(sessionId, now);
  if (!before) return undefined;
  const parts = (
    [
      [appeared, [...now].filter((name) => !before.has(name))],
      [gone, [...before].filter((name) => !now.has(name))],
    ] as const
  ).flatMap(([text, names]) =>
    names.length ? [text.trim().replace("{{names}}", () => names.sort().join(", "))] : [],
  );
  return parts.length ? parts.join(" ") : undefined;
}
