import { createHash } from "node:crypto";
import { chmod, mkdir, symlink, writeFile } from "node:fs/promises";
import { dirname, join, resolve, sep } from "node:path";
import { inflateRawSync } from "node:zlib";

/** Reads chosen entries of a remote zip with HTTP Range requests, without fetching the rest. */

const END = 0x06054b50;
const CENTRAL = 0x02014b50;
const LOCAL = 0x04034b50;
const END_SEARCH = 22 + 65_535;
const MERGE_GAP = 1024 * 1024;
const GROUP_LIMIT = 24 * 1024 * 1024;
const PARALLEL = 4;
/** A download that sends nothing for this long has stalled. */
const IDLE_MS = 60_000;
const SYMLINK = 0o120000;
const TYPE_MASK = 0o170000;

export interface ZipEntry {
  name: string;
  method: number;
  crc: number;
  packed: number;
  size: number;
  mode: number;
  offset: number;
  /** Where the next entry (or the central directory) starts. */
  end: number;
}

export interface ZipIndex {
  url: string;
  size: number;
  /** SHA-256 of the central directory, which names the size and CRC of every entry. */
  sha256: string;
  entries: ZipEntry[];
}

async function range(
  url: string,
  spec: string,
  signal: AbortSignal,
  onBytes?: (count: number) => void,
): Promise<{ bytes: Uint8Array; total: number }> {
  const stalled = new AbortController();
  let timer = setTimeout(() => stalled.abort(new Error("The download stalled.")), IDLE_MS);
  try {
    const response = await fetch(url, {
      headers: { range: `bytes=${spec}` },
      signal: AbortSignal.any([signal, stalled.signal]),
    });
    if (response.status !== 206 || !response.body) {
      throw new Error(`Download failed: HTTP ${response.status} for a part of ${url}`);
    }
    const chunks: Uint8Array[] = [];
    let length = 0;
    for await (const chunk of response.body) {
      clearTimeout(timer);
      timer = setTimeout(() => stalled.abort(new Error("The download stalled.")), IDLE_MS);
      chunks.push(chunk);
      length += chunk.byteLength;
      onBytes?.(chunk.byteLength);
    }
    const header = response.headers.get("content-range") ?? "";
    return {
      bytes: Buffer.concat(chunks, length),
      total: Number(header.slice(header.lastIndexOf("/") + 1)),
    };
  } finally {
    clearTimeout(timer);
  }
}

export async function readZipIndex(url: string, signal: AbortSignal): Promise<ZipIndex> {
  // GitHub's storage refuses a suffix range, so the size comes first.
  const { total } = await range(url, "0-0", signal);
  if (!Number.isSafeInteger(total) || total < 22) throw new Error(`Not a zip file: ${url}`);
  const tail = await range(url, `${Math.max(0, total - END_SEARCH)}-${total - 1}`, signal);
  const view = Buffer.from(tail.bytes);
  let at = view.length - 22;
  while (at >= 0 && view.readUInt32LE(at) !== END) at -= 1;
  if (at < 0) throw new Error(`Not a zip file: ${url}`);
  const count = view.readUInt16LE(at + 10);
  const length = view.readUInt32LE(at + 12);
  const start = view.readUInt32LE(at + 16);
  // shortcut: no zip64 (4 GiB or 65535 entries), add its end record if an archive grows past that.
  if (count === 0xffff || start === 0xffffffff) throw new Error(`Zip64 is not supported: ${url}`);
  const central = Buffer.from((await range(url, `${start}-${start + length - 1}`, signal)).bytes);
  const entries: ZipEntry[] = [];
  let cursor = 0;
  for (let index = 0; index < count; index += 1) {
    if (central.readUInt32LE(cursor) !== CENTRAL) throw new Error(`Damaged zip index: ${url}`);
    const unix = central.readUInt8(cursor + 5) === 3;
    const nameLength = central.readUInt16LE(cursor + 28);
    entries.push({
      name: central.toString("utf8", cursor + 46, cursor + 46 + nameLength),
      method: central.readUInt16LE(cursor + 10),
      crc: central.readUInt32LE(cursor + 16),
      packed: central.readUInt32LE(cursor + 20),
      size: central.readUInt32LE(cursor + 24),
      mode: unix ? central.readUInt32LE(cursor + 38) >>> 16 : 0,
      offset: central.readUInt32LE(cursor + 42),
      end: start,
    });
    cursor +=
      46 + nameLength + central.readUInt16LE(cursor + 30) + central.readUInt16LE(cursor + 32);
  }
  entries.sort((a, b) => a.offset - b.offset);
  for (let index = 0; index + 1 < entries.length; index += 1) {
    const entry = entries[index] as ZipEntry;
    entry.end = (entries[index + 1] as ZipEntry).offset;
  }
  return {
    url,
    size: total,
    sha256: createHash("sha256").update(central).digest("hex"),
    entries,
  };
}

/** Neighbouring entries share one request. */
export function groupEntries(entries: readonly ZipEntry[]): ZipEntry[][] {
  const groups: ZipEntry[][] = [];
  for (const entry of entries) {
    const group = groups.at(-1);
    const first = group?.[0];
    const last = group?.at(-1);
    if (
      group &&
      first &&
      last &&
      entry.offset - last.end < MERGE_GAP &&
      entry.end - first.offset <= GROUP_LIMIT
    )
      group.push(entry);
    else groups.push([entry]);
  }
  return groups;
}

/** The place of an entry under the target; a path that leaves it is refused. */
export function entryPath(target: string, name: string): string {
  const path = resolve(target, name);
  if (!path.startsWith(resolve(target) + sep)) throw new Error(`Unsafe path in the zip: ${name}`);
  return path;
}

function unpack(entry: ZipEntry, group: Buffer, base: number): Buffer {
  const at = entry.offset - base;
  if (group.readUInt32LE(at) !== LOCAL) throw new Error(`Damaged zip entry: ${entry.name}`);
  const data = at + 30 + group.readUInt16LE(at + 26) + group.readUInt16LE(at + 28);
  const packed = group.subarray(data, data + entry.packed);
  if (entry.method !== 0 && entry.method !== 8)
    throw new Error(`Unsupported zip method ${entry.method}: ${entry.name}`);
  const bytes = entry.method === 8 ? inflateRawSync(packed) : packed;
  if (bytes.length !== entry.size || Bun.hash.crc32(bytes) !== entry.crc)
    throw new Error(`Damaged download: ${entry.name}`);
  return bytes;
}

export async function extractZip(
  index: ZipIndex,
  target: string,
  options: {
    wanted?(entry: ZipEntry): boolean;
    signal: AbortSignal;
    onProgress?(received: number, total: number): void;
  },
): Promise<void> {
  const groups = groupEntries(index.entries.filter(options.wanted ?? (() => true)));
  const span = (group: ZipEntry[]) => (group.at(-1)?.end ?? 0) - (group[0]?.offset ?? 0);
  const total = groups.reduce((sum, group) => sum + span(group), 0);
  let received = 0;
  const links: { path: string; to: string }[] = [];
  const queue = [...groups];
  const failed = new AbortController();
  const signal = AbortSignal.any([options.signal, failed.signal]);
  const worker = async () => {
    for (let group = queue.shift(); group; group = queue.shift()) {
      const base = group[0]?.offset ?? 0;
      const part = await range(index.url, `${base}-${base + span(group) - 1}`, signal, (count) => {
        received += count;
        options.onProgress?.(received, total);
      });
      const bytes = Buffer.from(part.bytes);
      for (const entry of group) {
        const path = entryPath(target, entry.name);
        if (entry.name.endsWith("/")) {
          await mkdir(path, { recursive: true });
          continue;
        }
        const data = unpack(entry, bytes, base);
        await mkdir(dirname(path), { recursive: true });
        if ((entry.mode & TYPE_MASK) === SYMLINK) links.push({ path, to: data.toString("utf8") });
        else {
          await writeFile(path, data);
          if (entry.mode & 0o777) await chmod(path, entry.mode & 0o777);
        }
      }
    }
  };
  await Promise.all(
    Array.from({ length: PARALLEL }, () =>
      worker().catch((error) => {
        failed.abort(error);
        throw error;
      }),
    ),
  );
  // Links come last, so that no file is ever written through one.
  for (const link of links) {
    entryPath(target, join(dirname(link.path), link.to).slice(resolve(target).length + 1));
    await symlink(link.to, link.path);
  }
}
