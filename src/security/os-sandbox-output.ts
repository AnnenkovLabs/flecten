const MAX_HEAD_BYTES = 1_048_576 - 512;
const MAX_TAIL_BYTES = 1_048_576 - 512;
const MIDDLE_OMITTED_MARKER = "\n[... middle output omitted; tail preserved below ...]\n";

export type OutputState = {
  headBytes: number;
  headChunks: Uint8Array[];
  tailBytes: number;
  tailChunks: Uint8Array[];
  truncated: boolean;
};

export function createOutputState(): OutputState {
  return {
    headBytes: 0,
    headChunks: [],
    tailBytes: 0,
    tailChunks: [],
    truncated: false,
  };
}

function appendChunk(state: OutputState, chunk: Uint8Array): void {
  let rest = chunk;
  if (state.headBytes < MAX_HEAD_BYTES) {
    const take = Math.min(rest.length, MAX_HEAD_BYTES - state.headBytes);
    if (take > 0) {
      state.headChunks.push(rest.subarray(0, take));
      state.headBytes += take;
      rest = rest.subarray(take);
    }
  }
  if (rest.length === 0) return;

  if (rest.length >= MAX_TAIL_BYTES) {
    if (state.tailBytes > 0 || rest.length > MAX_TAIL_BYTES) state.truncated = true;
    state.tailChunks = [rest.subarray(rest.length - MAX_TAIL_BYTES)];
    state.tailBytes = MAX_TAIL_BYTES;
    return;
  }

  state.tailChunks.push(rest);
  state.tailBytes += rest.length;
  while (state.tailBytes > MAX_TAIL_BYTES && state.tailChunks.length > 0) {
    state.truncated = true;
    const oldest = state.tailChunks[0];
    if (!oldest) break;
    const excess = state.tailBytes - MAX_TAIL_BYTES;
    if (oldest.length <= excess) {
      state.tailChunks.shift();
      state.tailBytes -= oldest.length;
    } else {
      state.tailChunks[0] = oldest.subarray(excess);
      state.tailBytes -= excess;
    }
  }
}

function trimLeadingContinuationBytes(buffer: Buffer): Buffer {
  let start = 0;
  while (start < buffer.length && ((buffer[start] ?? 0) & 0xc0) === 0x80) start += 1;
  return start === 0 ? buffer : buffer.subarray(start);
}

export function finalizeOutput(state: OutputState): string {
  const decoder = new TextDecoder();
  const head = decoder.decode(Buffer.concat(state.headChunks));
  const tailBuffer = Buffer.concat(state.tailChunks);
  const tail = state.truncated
    ? trimLeadingContinuationBytes(tailBuffer).toString("utf8")
    : decoder.decode(tailBuffer);
  if (!state.truncated) return `${head}${tail}`;
  return `${head}${MIDDLE_OMITTED_MARKER}${tail}`;
}

export function startSandboxCollector(
  stream: ReadableStream<Uint8Array>,
  state: OutputState,
  channel: "stdout" | "stderr",
  onOutput?: (text: string, channel: "stdout" | "stderr") => Promise<void>,
): { done: Promise<void>; cancel: () => void } {
  const reader = stream.getReader();
  const decoder = new TextDecoder();
  const done = (async () => {
    try {
      while (true) {
        const { value: chunk, done: eof } = await reader.read();
        if (eof) break;
        const decoded = decoder.decode(chunk, { stream: true });
        await onOutput?.(decoded, channel);
        appendChunk(state, chunk);
      }
      const final = decoder.decode();
      await onOutput?.(final, channel);
    } catch {
      // Pipe cancelled or closed after exit.
    } finally {
      reader.releaseLock();
    }
  })();
  return {
    done,
    cancel: () => {
      void reader.cancel().catch(() => undefined);
    },
  };
}
