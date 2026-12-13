/**
 * Splits a byte stream into lines. Multi-byte characters that straddle two chunks are decoded
 * whole, and a line without an end never buffers more than `maxChars`: the rest of it is
 * dropped and reported once.
 */
export async function pumpLines(
  stream: ReadableStream<Uint8Array>,
  maxChars: number,
  onLine: (line: string) => void,
  onOversize: () => void,
): Promise<void> {
  const decoder = new TextDecoder();
  let buffer = "";
  let scanned = 0;
  let skipping = false;

  const take = (raw: string): void => {
    if (skipping) {
      skipping = false;
      return;
    }
    const line = raw.endsWith("\r") ? raw.slice(0, -1) : raw;
    if (line.trim().length > 0) onLine(line);
  };

  for await (const chunk of stream) {
    buffer += decoder.decode(chunk, { stream: true });
    for (let end = buffer.indexOf("\n", scanned); end >= 0; end = buffer.indexOf("\n")) {
      take(buffer.slice(0, end));
      buffer = buffer.slice(end + 1);
    }
    scanned = buffer.length;
    if (buffer.length > maxChars) {
      buffer = "";
      scanned = 0;
      if (!skipping) {
        skipping = true;
        onOversize();
      }
    }
  }
  buffer += decoder.decode();
  if (buffer.length > 0) take(buffer);
}
