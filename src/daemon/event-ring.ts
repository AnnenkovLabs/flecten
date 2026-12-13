export interface RingEntry {
  readonly cursor: number;
  /** One JSON document exactly as the runtime wrote it. */
  readonly line: string;
  /** Set on a reply: only the connections of this client see the entry. */
  readonly clientId?: string;
}

export interface RingLimits {
  maxEntries: number;
  /** UTF-16 code units of all retained lines together. */
  maxChars: number;
}

export const DEFAULT_RING_LIMITS: RingLimits = {
  maxEntries: 5_000,
  maxChars: 16 * 1024 * 1024,
};

/**
 * The recent messages of one workspace, so a connection that dropped continues where it
 * stopped. The ring answers one question honestly: either it still holds everything after a
 * cursor, or it says the cursor is gone and the client reloads state. It never returns a
 * replay with a hole in it.
 */
export class EventRing {
  readonly #entries: RingEntry[] = [];
  #chars = 0;
  /** Entries at or below this cursor are no longer held. */
  #floor: number;
  #head: number;

  constructor(
    private readonly nextCursor: () => number,
    floor: number,
    private readonly limits: RingLimits = DEFAULT_RING_LIMITS,
  ) {
    this.#floor = floor;
    this.#head = floor;
  }

  /** The cursor of the newest message, or the starting point of an empty ring. */
  get head(): number {
    return this.#head;
  }

  append(line: string, clientId?: string): RingEntry {
    const entry: RingEntry = {
      cursor: this.nextCursor(),
      line,
      ...(clientId === undefined ? {} : { clientId }),
    };
    this.#head = entry.cursor;
    this.#entries.push(entry);
    this.#chars += line.length;
    while (this.#entries.length > this.limits.maxEntries || this.#chars > this.limits.maxChars) {
      const evicted = this.#entries.shift();
      if (evicted === undefined) break;
      this.#chars -= evicted.line.length;
      this.#floor = evicted.cursor;
    }
    return entry;
  }

  /** What `clientId` missed after `cursor`, or null when the ring no longer covers it. */
  after(cursor: number, clientId?: string): RingEntry[] | null {
    if (cursor < this.#floor || cursor > this.#head) return null;
    return this.#entries.filter(
      (entry) =>
        entry.cursor > cursor && (entry.clientId === undefined || entry.clientId === clientId),
    );
  }
}
