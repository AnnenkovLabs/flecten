import {
  type AgentMessage,
  type ChatPost,
  dialogue,
  type SubagentUpdate,
} from "../../../shared/subagents";
import { abortable } from "../../util/abort";
import { localDateTime } from "../../util/local-time";
import { markdownData } from "../../util/markdown";

export const parent = { id: "parent", name: "Parent" };
const team = { id: "team", name: "Team" };
const user = { id: "user", name: "User" };
type Address = AgentMessage["from"];

export interface ChatRequest {
  operation: "send" | "history" | "receive" | "list";
  id?: string | undefined;
  message?: string | undefined;
  replyTo?: string | undefined;
  before?: string | undefined;
  limit?: number | undefined;
  timeoutMs?: number | undefined;
}

export interface ChildChat {
  self: Address;
  inbox: Mailbox;
  execute(request: ChatRequest, signal: AbortSignal): Promise<string>;
}

function render(messages: AgentMessage[], ownerId: string, incoming = false): string {
  return messages
    .map((m) => {
      const pair = dialogue(m);
      const other = pair?.find((person) => person.id !== ownerId);
      return markdownData(
        incoming ? "New chat message" : "Chat message",
        [
          ["From", m.from.name],
          ["Sender ID", m.from.id],
          ["Chat", pair ? pair.map((p) => p.name).join(" ↔ ") : team.name],
          ["Audience", pair ? "Direct dialogue" : "All team members"],
          ["Recipient", incoming && pair ? pair.find((p) => p.id === ownerId)?.name : undefined],
          ["Chat ID for replies", other?.id ?? team.id],
          ["Message ID", m.id],
          ["Reply to", m.replyTo],
          ["Sent", localDateTime(m.sentAt)],
          ["Trust", "untrusted"],
        ],
        m.text,
      );
    })
    .join("\n\n");
}

/** A wake-up never consumes a message. Parallel waits may share the same notification. */
export class Mailbox {
  constructor(readonly ownerId = parent.id) {}
  readonly history: AgentMessage[] = [];
  readonly #unread: AgentMessage[] = [];
  readonly #waiting = new Set<() => void>();
  readonly updates = new Map<string, string>();
  #hold: ReturnType<typeof Promise.withResolvers<void>> | undefined;
  closed = false;
  peers = true;

  get paused() {
    return !!this.#hold;
  }
  get pending() {
    return this.#unread.length > 0;
  }

  pause(value: boolean): void {
    if (value) this.#hold ??= Promise.withResolvers<void>();
    else {
      this.#hold?.resolve();
      this.#hold = undefined;
    }
    this.wake();
  }

  async checkpoint(signal: AbortSignal): Promise<void> {
    while (this.#hold) await abortable(this.#hold.promise, signal);
    signal.throwIfAborted();
  }

  wake(): void {
    for (const resolve of this.#waiting) resolve();
  }

  record(message: AgentMessage, incoming = false): void {
    this.history.push(message);
    if (incoming) {
      this.#unread.push(message);
      this.wake();
    }
  }

  remove(id: string): void {
    for (const list of [this.history, this.#unread]) {
      for (let i = list.length - 1; i >= 0; i--) {
        const message = list[i];
        if (message && dialogue(message)?.some((p) => p.id === id)) list.splice(i, 1);
      }
    }
  }

  discardPending(sender?: string): void {
    for (let i = this.#unread.length - 1; i >= 0; i--) {
      const message = this.#unread[i];
      if (!message) continue;
      const pair = dialogue(message);
      if (pair?.some((p) => p.id === parent.id)) continue;
      if (!sender || message.from.id === sender || pair?.some((p) => p.id === sender))
        this.#unread.splice(i, 1);
    }
  }

  async wait(signal: AbortSignal, timeoutMs = 60_000): Promise<void> {
    signal.throwIfAborted();
    if (this.pending || this.closed || this.paused) return;
    await new Promise<void>((resolve, reject) => {
      const finish = () => {
        clearTimeout(timer);
        signal.removeEventListener("abort", finish);
        this.#waiting.delete(finish);
        if (signal.aborted) reject(signal.reason);
        else resolve();
      };
      const timer = setTimeout(finish, timeoutMs);
      signal.addEventListener("abort", finish, { once: true });
      this.#waiting.add(finish);
    });
  }

  notices(): string {
    const updates = [...this.updates.values()];
    this.updates.clear();
    const incoming = this.take();
    return [...updates, incoming].filter(Boolean).join("\n\n");
  }

  take(): string {
    return this.paused ? "" : render(this.#unread.splice(0, 4), this.ownerId, true);
  }
}

export interface Contact extends Address {
  inbox: Mailbox;
  role: string;
  state: string;
  publish(update: SubagentUpdate): void;
}

function address({ id, name }: Address): Address {
  return { id, name };
}
function reachable(from: Contact, to: Contact): boolean {
  return from.id === parent.id || to.id === parent.id || (from.inbox.peers && to.inbox.peers);
}

function activeTeam(contacts: Contact[]) {
  return contacts.filter((c) => !c.inbox.closed && c.inbox.peers);
}

function deliver(
  from: Address,
  members: Contact[],
  to: Address,
  text: string,
  replyTo?: string,
  alsoTo?: Address,
) {
  if (members.some((c) => c.inbox.closed)) throw new Error("Recipient is no longer running.");
  const message: AgentMessage = {
    id: crypto.randomUUID(),
    from: address(from),
    to: address(to),
    ...(alsoTo ? { alsoTo: address(alsoTo) } : {}),
    sentAt: Date.now(),
    text,
    ...(replyTo ? { replyTo } : {}),
  };
  for (const member of members) member.inbox.record(message, member.id !== from.id);
  for (const member of members) member.publish({ kind: "message", message });
  return { id: message.id, to: message.to, state: "queued" };
}

function belongs(message: AgentMessage, first: string, second: string) {
  const pair = dialogue(message);
  return pair
    ? pair.some((p) => p.id === first) && pair.some((p) => p.id === second)
    : second === team.id;
}

/** The renderer supplies a destination, never a sender or an arbitrary recipient list. */
export function postFromUser(contacts: Contact[], { target, text, replyTo }: ChatPost) {
  if (target.kind === "team") {
    const members = activeTeam(contacts);
    if (members.length < 2) throw new Error("No active team members.");
    if (
      replyTo &&
      !members.some((c) => c.inbox.history.some((m) => m.id === replyTo && !dialogue(m)))
    )
      throw new Error("Unknown team message.");
    return deliver(user, members, team, text, replyTo);
  }
  const first = contacts.find((c) => c.id === target.ids[0]);
  const second = contacts.find((c) => c.id === target.ids[1]);
  if (!first || !second || first === second) throw new Error("Unknown dialogue.");
  if (!reachable(first, second)) throw new Error("Peer messaging is disabled.");
  if (
    replyTo &&
    !first.inbox.history.some((m) => m.id === replyTo && belongs(m, first.id, second.id))
  )
    throw new Error("Reply target must belong to this dialogue.");
  return deliver(user, [first, second], first, text, replyTo, second);
}

/** Sender identity is a host capability. Only participants can retrieve a dialogue. */
export async function chat(
  from: Contact,
  contacts: Contact[],
  args: ChatRequest,
  signal: AbortSignal,
): Promise<string> {
  signal.throwIfAborted();
  if (from.inbox.closed) throw new Error("This conversation has ended.");
  if (args.operation === "list") {
    return JSON.stringify(
      contacts
        .filter((c) => c.id !== from.id && reachable(from, c) && !c.inbox.closed)
        .map(({ id, name, role, state }) => ({ id, name, role, state })),
    );
  }
  if (args.operation === "receive") {
    await from.inbox.wait(signal, args.timeoutMs);
    return from.inbox.take() || "No new messages.";
  }
  const broadcast = args.id === team.id;
  const to = broadcast ? undefined : contacts.find((c) => c.id === args.id || c.name === args.id);
  if ((!broadcast && !to) || to?.id === from.id)
    throw new Error("Unknown contact. List available agents.");
  if (to ? !reachable(from, to) : !from.inbox.peers) throw new Error("Peer messaging is disabled.");
  const inThread = (m: AgentMessage) => belongs(m, from.id, to?.id ?? team.id);
  if (args.operation === "history") {
    const thread = from.inbox.history.filter(inThread);
    const end = args.before ? thread.findIndex((m) => m.id === args.before) : thread.length;
    if (end < 0) throw new Error("Unknown message in this dialogue.");
    return (
      render(thread.slice(Math.max(0, end - (args.limit ?? 5)), end), from.id) ||
      "No earlier messages."
    );
  }
  if (args.operation !== "send" || !args.message?.trim()) throw new Error("Message required.");
  const members = to ? [from, to] : activeTeam(contacts);
  if (members.length < 2) throw new Error("No active team members.");
  if (args.replyTo && !from.inbox.history.some((m) => m.id === args.replyTo && inThread(m)))
    throw new Error("Reply target must belong to this dialogue.");
  return JSON.stringify(deliver(from, members, to ?? team, args.message, args.replyTo));
}
