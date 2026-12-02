export const MAX_AGENT_LINE_BYTES = 8 * 1024 * 1024;

function decodeLine(raw) {
  const trimmed = raw.length > 0 && raw[raw.length - 1] === 0x0d ? raw.subarray(0, -1) : raw;
  return trimmed.toString("utf8");
}

function watchStreamLines(stream, maxBytes, onLine, onOverflow) {
  let chunks = [];
  let chunkBytes = 0;
  let skipping = false;
  let closed = false;

  const onData = (input) => {
    if (closed) return;
    const data = Buffer.isBuffer(input) ? input : Buffer.from(input);
    let offset = 0;
    while (offset < data.length) {
      const nl = data.indexOf(0x0a, offset);
      if (skipping) {
        if (nl === -1) return;
        skipping = false;
        offset = nl + 1;
        continue;
      }
      const end = nl === -1 ? data.length : nl;
      const sliceLen = end - offset;
      if (chunkBytes + sliceLen > maxBytes) {
        chunks = [];
        chunkBytes = 0;
        onOverflow();
        if (nl === -1) {
          skipping = true;
          return;
        }
        offset = nl + 1;
        continue;
      }
      if (nl === -1) {
        chunks.push(data.subarray(offset));
        chunkBytes += sliceLen;
        return;
      }
      const raw = chunks.length === 0 ? data.subarray(offset, nl) : Buffer.concat([...chunks, data.subarray(offset, nl)]);
      chunks = [];
      chunkBytes = 0;
      onLine(decodeLine(raw));
      offset = nl + 1;
    }
  };

  const onEnd = () => {
    if (closed || skipping || chunkBytes === 0) return;
    const raw = chunks.length === 1 ? chunks[0] : Buffer.concat(chunks);
    chunks = [];
    chunkBytes = 0;
    onLine(decodeLine(raw));
  };

  stream.on("data", onData);
  stream.on("end", onEnd);
  return () => {
    if (closed) return;
    closed = true;
    chunks = [];
    chunkBytes = 0;
    stream.removeListener("data", onData);
    stream.removeListener("end", onEnd);
  };
}

/** Each reader belongs to one child generation, with a hard byte cap per JSONL line. */
export function watchAgentOutput(
  child,
  { current, message, stderr, invalid, exited, failed, maxLineBytes = MAX_AGENT_LINE_BYTES },
) {
  const closeStdout = watchStreamLines(
    child.stdout,
    maxLineBytes,
    (line) => {
      if (!current() || line.trim().length === 0) return;
      let value;
      try {
        value = JSON.parse(line);
      } catch {
        invalid();
        return;
      }
      if (value === null || typeof value !== "object" || Array.isArray(value)) {
        invalid();
        return;
      }
      message(value);
    },
    () => {
      if (current()) invalid();
    },
  );
  const closeStderr = watchStreamLines(
    child.stderr,
    maxLineBytes,
    (line) => {
      if (current()) stderr(line);
    },
    () => {
      if (current()) stderr("[agent stderr line truncated: exceeded byte limit]");
    },
  );
  const close = () => {
    closeStdout();
    closeStderr();
  };
  child.on("error", (error) => {
    close();
    if (current()) failed(error);
  });
  // close follows stdout/stderr draining; exit can precede the last startup error.
  child.on("close", (code, signal) => {
    close();
    if (current()) exited(code, signal);
  });
  return close;
}
