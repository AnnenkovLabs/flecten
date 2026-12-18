import { type CommandInput, flag, required } from "./server-input";
import { MAX_IPC_LINE_BYTES } from "./sidecar-broker";

// Leave room for response metadata on the smaller of the two runtime transports.
const PAGE_BYTES = MAX_IPC_LINE_BYTES - 16_384;
const IDLE_MS = 45_000;
const MAX_READERS = 4;

/** Pin the selected branch or replay cursor while its events cross the wire. */
export function historyPages<T extends { events: unknown[] }>() {
  interface Reader {
    id: string;
    snapshot: T;
    offset: number;
    timer: ReturnType<typeof setTimeout>;
  }
  const pending = new Map<string, Reader>();
  const release = (token: string) => {
    clearTimeout(pending.get(token)?.timer);
    pending.delete(token);
  };

  return async (input: CommandInput, id: string, load: () => T | Promise<T>) => {
    if (!flag(input, "paged")) return load();
    let snapshot: T;
    let offset = 0;
    if (input.pageToken !== undefined) {
      const token = required(input, "pageToken");
      const reader = pending.get(token);
      if (!reader || reader.id !== id) throw new Error("History page expired or unavailable");
      release(token);
      ({ snapshot, offset } = reader);
    } else {
      snapshot = await load();
    }

    const { events, ...metadata } = snapshot;
    let bytes = Buffer.byteLength(JSON.stringify(metadata)) + 16;
    let end = offset;
    while (end < events.length) {
      bytes += Buffer.byteLength(JSON.stringify(events[end])) + 1;
      if (bytes > PAGE_BYTES) break;
      end++;
    }
    if ((end === offset && end < events.length) || (events.length === 0 && bytes > PAGE_BYTES)) {
      throw new Error("A history entry exceeds the transport limit");
    }
    const page = { ...metadata, events: events.slice(offset, end) };
    if (end === events.length) return page;
    const oldest = pending.keys().next().value;
    if (pending.size >= MAX_READERS && oldest) release(oldest);
    const nextPage = crypto.randomUUID();
    const timer = setTimeout(() => release(nextPage), IDLE_MS);
    timer.unref();
    pending.set(nextPage, { id, snapshot, offset: end, timer });
    return { ...page, nextPage };
  };
}
