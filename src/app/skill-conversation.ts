import type { Event } from "../core/types";

export interface ConversationEntry {
  role: "user" | "assistant";
  text: string;
}

const MAX_CONVERSATIONS = 128;
const MAX_ENTRIES = 8;
const MAX_ENTRY_CHARS = 2000;

function entryOf(event: Event): ConversationEntry | undefined {
  if (event.type === "session.started")
    return event.internal ? undefined : { role: "user", text: event.prompt };
  if (event.type === "steer.applied") return { role: "user", text: event.text };
  if (event.type === "message.finished")
    return { role: "assistant", text: event.summary ?? event.text };
  return undefined;
}

/** The recent exchange of each chat, so "go ahead" still says what the work is about. */
export class SkillConversations {
  readonly #recent = new Map<string, ConversationEntry[]>();

  constructor(private readonly events: (id: string) => Promise<readonly Event[]>) {}

  add(id: string, role: ConversationEntry["role"], text: string): void {
    const trimmed = text.trim();
    if (!trimmed) return;
    const entries = this.#recent.get(id);
    // A chat opened from disk is read once, together with this message, when it is needed.
    if (!entries) return;
    entries.push({ role, text: trimmed.slice(0, MAX_ENTRY_CHARS) });
    if (entries.length > MAX_ENTRIES) entries.shift();
  }

  forget(id: string): void {
    this.#recent.delete(id);
  }

  /**
   * Entries before the message being considered. A chat seen for the first time is read from its
   * log, which may already end with that message.
   */
  async before(id: string, message?: string): Promise<ConversationEntry[]> {
    const known = this.#recent.get(id);
    if (known) return [...known];
    const current = message?.trim().slice(0, MAX_ENTRY_CHARS);
    let entries: ConversationEntry[] = [];
    for (const event of await this.events(id).catch(() => [])) {
      const entry = entryOf(event);
      if (entry?.text.trim())
        entries.push({ ...entry, text: entry.text.trim().slice(0, MAX_ENTRY_CHARS) });
    }
    const last = entries.findLastIndex((entry) => entry.role === "user");
    if (current !== undefined && entries[last]?.text === current) entries = entries.slice(0, last);
    entries = entries.slice(-MAX_ENTRIES);
    this.#recent.set(id, current ? [...entries, { role: "user", text: current }] : [...entries]);
    while (this.#recent.size > MAX_CONVERSATIONS) {
      const oldest = this.#recent.keys().next().value;
      if (oldest === undefined) break;
      this.#recent.delete(oldest);
    }
    return entries;
  }
}
