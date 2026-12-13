import { expect, test } from "bun:test";
import { PassThrough } from "node:stream";
import { createBoundedLineReader } from "../../src/app/sidecar-attach";
import { pumpLines } from "../../src/daemon/line-pump";

function chunks(parts: Uint8Array[]): ReadableStream<Uint8Array> {
  return new ReadableStream<Uint8Array>({
    start(controller) {
      for (const part of parts) controller.enqueue(part);
      controller.close();
    },
  });
}

/** Cuts the bytes at a fixed odd size, so characters of several bytes straddle two chunks. */
function split(text: string, size: number): Uint8Array[] {
  const bytes = new TextEncoder().encode(text);
  const parts: Uint8Array[] = [];
  for (let start = 0; start < bytes.length; start += size) {
    parts.push(bytes.slice(start, start + size));
  }
  return parts;
}

const TEXT = JSON.stringify({ text: "привет, мир ✓ ".repeat(40) });

test("decodes characters split across chunks and keeps lines whole", async () => {
  const lines: string[] = [];
  let oversize = 0;
  await pumpLines(
    chunks(split(`${TEXT}\r\n\n${TEXT}\nlast`, 7)),
    100_000,
    (line) => lines.push(line),
    () => {
      oversize += 1;
    },
  );
  expect(lines).toEqual([TEXT, TEXT, "last"]);
  expect(oversize).toBe(0);
});

test("drops a line that never ends, reports it once and recovers", async () => {
  const lines: string[] = [];
  let oversize = 0;
  const input = `${"x".repeat(100)}${"y".repeat(100)}\n{"ok":true}\n`;
  await pumpLines(
    chunks(split(input, 30)),
    64,
    (line) => lines.push(line),
    () => {
      oversize += 1;
    },
  );
  expect(oversize).toBe(1);
  expect(lines).toEqual(['{"ok":true}']);
});

test("the sidecar line reader decodes characters split across chunks", async () => {
  const stream = new PassThrough();
  const lines: string[] = [];
  let closed = false;
  createBoundedLineReader(stream, {
    onLine: (line) => lines.push(line),
    onOversize: () => undefined,
    onClose: () => {
      closed = true;
    },
  });
  for (const part of split(`${TEXT}\n${TEXT}\n`, 5)) stream.write(part);
  stream.end();
  await Bun.sleep(20);
  expect(lines).toEqual([TEXT, TEXT]);
  expect(closed).toBe(true);
});
