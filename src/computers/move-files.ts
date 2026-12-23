import { mkdir, open, stat } from "node:fs/promises";
import { dirname, join } from "node:path";
import { z } from "zod";
import type { MoveFile } from "../../shared/moves";
import { DaemonError } from "../daemon/problem";
import { Mutex } from "../util/mutex";
import type { Connection } from "./connection";

/** The most one request carries, in either direction. */
export const CHUNK = 8 * 1024 * 1024;
const CHUNK_MS = 5 * 60_000;
const Size = z.object({ size: z.number().int().nonnegative() });
const writing = new Map<string, Mutex>();

export async function sizeOf(path: string) {
  return (await stat(path).catch(() => undefined))?.size ?? 0;
}

/**
 * Appends only when the file has exactly `offset` bytes. What arrived before a lost connection
 * stays, so the next try starts behind it.
 */
export function append(
  path: string,
  offset: number,
  pieces: AsyncIterable<Uint8Array> | Uint8Array[],
): Promise<{ ok: boolean; size: number }> {
  let mutex = writing.get(path);
  if (!mutex) {
    mutex = new Mutex();
    writing.set(path, mutex);
  }
  return mutex.run(async () => {
    await mkdir(dirname(path), { recursive: true, mode: 0o700 });
    const handle = await open(path, "a", 0o600);
    try {
      let { size } = await handle.stat();
      if (size !== offset) return { ok: false, size };
      let taken = 0;
      for await (const piece of pieces) {
        taken += piece.byteLength;
        if (taken > CHUNK) throw new DaemonError(413, "too_large", "a chunk exceeds 8 MiB");
        await handle.appendFile(piece);
        size += piece.byteLength;
      }
      return { ok: true, size };
    } finally {
      await handle.close();
    }
  });
}

type Bytes = Uint8Array<ArrayBuffer>;

/** One end of a transfer: the package folder here, or the one on an added computer. */
export interface Side {
  size(file: MoveFile["name"], signal: AbortSignal): Promise<number>;
  read(file: MoveFile["name"], offset: number, signal: AbortSignal): Promise<Bytes>;
  /** Answers how many bytes the file has afterwards. */
  write(file: MoveFile["name"], offset: number, bytes: Bytes, signal: AbortSignal): Promise<number>;
}

export function localSide(dir: string): Side {
  return {
    size: (file) => sizeOf(join(dir, file)),
    read: async (file, offset) =>
      Bun.file(join(dir, file))
        .slice(offset, offset + CHUNK)
        .bytes(),
    write: async (file, offset, bytes) => (await append(join(dir, file), offset, [bytes])).size,
  };
}

export function peerSide(connection: Connection, id: string): Side {
  const call = async (
    method: string,
    file: string,
    offset: number,
    signal: AbortSignal,
    body?: Uint8Array<ArrayBuffer>,
  ) => {
    // A request into a network that is gone would otherwise wait out its whole time limit.
    const down = new AbortController();
    const unsubscribe = connection.onDown(() => down.abort());
    try {
      const response = await connection.call(
        method,
        `/api/computer/moves/${id}/${file}?offset=${offset}`,
        {
          signal: AbortSignal.any([signal, down.signal, AbortSignal.timeout(CHUNK_MS)]),
          ...(body ? { body, headers: { "content-type": "application/octet-stream" } } : {}),
        },
      );
      if (!response.ok && response.status !== 409)
        throw new Error(`The computer answered ${response.status}.`);
      return new Uint8Array(await response.arrayBuffer());
    } finally {
      unsubscribe();
    }
  };
  const written = async (file: string, offset: number, bytes: Bytes, signal: AbortSignal) => {
    const answer = await call("PUT", file, offset, signal, bytes);
    return Size.parse(JSON.parse(new TextDecoder().decode(answer))).size;
  };
  return {
    // An empty write changes nothing and tells how much is there already.
    size: (file, signal) => written(file, 0, new Uint8Array(), signal),
    read: (file, offset, signal) => call("GET", file, offset, signal),
    write: written,
  };
}

/** Carries the files over, going on behind what the other side already has. */
export async function transfer(
  files: MoveFile[],
  from: Side,
  to: Side,
  signal: AbortSignal,
  progress: (bytes: number) => void,
) {
  let done = 0;
  for (const file of files) {
    let offset = await to.size(file.name, signal);
    while (offset < file.bytes) {
      signal.throwIfAborted();
      progress(done + offset);
      const chunk = await from.read(file.name, offset, signal);
      if (!chunk.byteLength) throw new Error("The package is shorter than its manifest.");
      offset = await to.write(file.name, offset, chunk, signal);
    }
    if (offset !== file.bytes) throw new Error("The package there does not match its manifest.");
    done += file.bytes;
    progress(done);
  }
}
