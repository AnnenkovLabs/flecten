import type { Move, MoveMark } from "../../../../shared/moves";
import { carryComposerText, draftKey } from "../composer/drafts.svelte";
import { onAgentEvent } from "../desktop";
import { t } from "../i18n.svelte";
import { placeKey } from "../place";
import { selectProjectAt } from "../server/open";
import { toast } from "../toast.svelte";
import { call, type MoveFrom } from "./api";
import { computers } from "./store.svelte";
import { moveErrorText } from "./texts";

/** What the list of chats says about a chat that moved, or is moving. */
export type ChatMark = Pick<MoveMark, "state" | "peer">;

/** What the person has to know about moving the chat at one place. */
export type ChatMoveState =
  | { kind: "moving"; name: string; move?: Move }
  | { kind: "waiting" | "unknown" | "failed"; name: string; move: Move }
  | { kind: "left"; name: string; peer: MoveFrom };

const is = (location: string | null, cwd: string | null, at: MoveFrom) =>
  (location ?? undefined) === at.location && cwd === at.cwd;

/**
 * `moves` are those this window may still believe: a finished one only while the lists of chats are
 * older than it. `offline` names a computer that cannot be reached now.
 */
export function moveState(
  moves: readonly Move[],
  sessionId: string,
  at: MoveFrom,
  mark: ChatMark | undefined,
  offline: (location: string) => string | undefined,
): ChatMoveState | null {
  const move = moves
    .filter((item) => item.sessionId === sessionId)
    .reduce<Move | undefined>(
      (last, item) => (last && last.startedAt > item.startedAt ? last : item),
      undefined,
    );
  if (move && is(move.from.location, move.from.cwd, at)) {
    const { name } = move.to;
    // `closed` is a move the person took back: the chat simply stayed.
    if (move.state === "failed")
      return move.error === "closed" ? null : { kind: "failed", name, move };
    if (move.state === "unknown") return { kind: "unknown", name, move };
    if (move.state === "moving") {
      const gone = [move.to.location, move.from.location]
        .map((location) => (location ? offline(location) : undefined))
        .find(Boolean);
      return gone ? { kind: "waiting", name: gone, move } : { kind: "moving", name, move };
    }
    const cwd = move.landed?.cwd ?? move.to.cwd;
    return cwd
      ? { kind: "left", name, peer: { location: move.to.location ?? undefined, cwd } }
      : null;
  }
  // It has arrived here, or is on its way here.
  if (move && is(move.to.location, move.landed?.cwd ?? move.to.cwd, at)) return null;
  if (!mark || mark.state === "arrived") return null;
  const { name, location, cwd } = mark.peer;
  if (mark.state === "leaving") return { kind: "moving", name };
  return { kind: "left", name, peer: { location: location ?? undefined, cwd } };
}

/** The sessions the lists know in one folder. */
function folder(at: MoveFrom) {
  const list = at.location
    ? (computers.known[at.location]?.projects ?? [])
    : computers.local().filter((project) => !project.location);
  return list.find((project) => project.path === at.cwd);
}

class MovesStore {
  list = $state.raw<Move[]>([]);
  #dismissed = $state.raw<ReadonlySet<string>>(new Set());
  /** Moves this window saw finish: the lists of chats may not know about them yet. */
  #live = new Set<string>();
  #loaded = false;

  connect() {
    const stop = onAgentEvent((event) => {
      if (event.type === "computers.moves.changed") this.#apply(event.moves);
      else if (event.type === "status" && !this.#loaded) void this.#load();
    });
    return stop;
  }

  async #load() {
    this.#loaded = true;
    try {
      const { moves } = await call("computers.moves", {});
      // Events that came meanwhile are newer than this answer.
      const newer = new Set(this.list.map((move) => move.id));
      this.list = [...moves.filter((move) => !newer.has(move.id)), ...this.list];
    } catch {
      this.#loaded = false;
    }
  }

  #apply(moves: Move[]) {
    const before = new Map(this.list.map((move) => [move.id, move.state]));
    const finished = moves.filter(
      (move) => move.state === "done" && before.get(move.id) !== "done",
    );
    for (const move of finished) this.#live.add(move.id);
    this.list = moves;
    for (const move of finished) this.#arrived(move);
  }

  mark(at: MoveFrom, sessionId: string): ChatMark | undefined {
    const sessions: readonly { id: string }[] = folder(at)?.sessions ?? [];
    const session = sessions.find((item) => item.id === sessionId);
    return (session as { moved?: ChatMark } | undefined)?.moved;
  }

  line(at: MoveFrom, sessionId: string, mark: ChatMark | undefined): ChatMoveState | null {
    const believed = this.list.filter((move) => move.state !== "done" || this.#live.has(move.id));
    const state = moveState(believed, sessionId, at, mark, (location) => {
      const computer = computers.find(location);
      return computer && computer.status !== "online" ? computer.name : undefined;
    });
    // A dismissed failure also hides a mark that the lists have not dropped yet.
    return state?.kind === "failed" && this.#dismissed.has(state.move.id) ? null : state;
  }

  async start(input: {
    from: MoveFrom;
    sessionId: string;
    to: { location?: string | undefined; cwd?: string | undefined };
    include: string[];
  }): Promise<void> {
    const { move } = await call("computers.move", input);
    if (!this.list.some((item) => item.id === move.id)) this.list = [...this.list, move];
  }

  async cancel(move: Move): Promise<void> {
    try {
      await call("computers.move.cancel", { id: move.id });
    } catch (error) {
      toast.error(error instanceof Error ? error.message : moveErrorText("failed", move.to.name));
    }
  }

  dismiss(id: string): void {
    this.#dismissed = new Set([...this.#dismissed, id]);
  }

  #arrived(move: Move) {
    const cwd = move.landed?.cwd ?? move.to.cwd;
    if (!cwd) return;
    const from = { location: move.from.location ?? undefined, cwd: move.from.cwd };
    const to = { location: move.to.location ?? undefined, cwd };
    const front = computers.front();
    const inFront =
      front.sessionId === move.sessionId &&
      (front.location === from.location || front.location === to.location);
    if (inFront && !front.dirty) return void this.open(move.sessionId, from, to);
    toast.show(t("{0} continues on {1}", [move.title, move.to.name]), {
      label: t("Open"),
      run: () => void this.open(move.sessionId, from, to),
    });
  }

  /** Shows the chat where it is now, with what was typed into it. */
  async open(sessionId: string, from: MoveFrom, to: MoveFrom): Promise<void> {
    const front = computers.front();
    if (front.dirty) {
      toast.show(t("Save or close modified files in the IDE before switching projects"));
      return;
    }
    carryComposerText(
      draftKey(placeKey(from.cwd, from.location), sessionId),
      draftKey(placeKey(to.cwd, to.location), sessionId),
    );
    if (front.sessionId === sessionId && front.location === to.location && front.cwd === to.cwd)
      return front.reload?.();
    try {
      // A chat without a project stays without one.
      const projectRoot = folder(to)?.projectRoot === null ? null : to.cwd;
      await selectProjectAt({ path: to.cwd, projectRoot, location: to.location }, sessionId);
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error));
    }
  }
}

export const moves = new MovesStore();
