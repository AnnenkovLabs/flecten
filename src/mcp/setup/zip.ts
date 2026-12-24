import { inflateRawSync } from "node:zlib";

const MAX_UNPACKED = 500 * 1024 * 1024;
const MAX_ENTRIES = 20_000;

export interface ZipEntry {
  name: string;
  directory: boolean;
  executable: boolean;
  /** Unpacks the entry. All entries of one archive share the size budget. */
  read(): Buffer;
}

const bad = (reason: string) => new Error(`Invalid extension file: ${reason}`);

function safeName(name: string): boolean {
  if (name.includes("\\") || name.includes("\0") || name[1] === ":") return false;
  const parts = (name.endsWith("/") ? name.slice(0, -1) : name).split("/");
  return parts.every((part) => part !== "" && part !== "." && part !== "..");
}

/** A minimal ZIP reader: stored and deflate entries, no encryption, no ZIP64. */
export function readZip(data: Buffer): ZipEntry[] {
  let end = data.length - 22;
  while (end >= 0 && end >= data.length - 22 - 0xffff && data.readUInt32LE(end) !== 0x06054b50)
    end -= 1;
  if (end < 0 || data.readUInt32LE(end) !== 0x06054b50) throw bad("not a ZIP archive");
  const count = data.readUInt16LE(end + 10);
  let at = data.readUInt32LE(end + 16);
  if (count === 0xffff || at === 0xffffffff) throw bad("ZIP64 is not supported");
  if (count > MAX_ENTRIES) throw bad("too many files");
  let budget = MAX_UNPACKED;
  const names = new Set<string>();
  const entries: ZipEntry[] = [];
  for (let index = 0; index < count; index += 1) {
    if (data.readUInt32LE(at) !== 0x02014b50) throw bad("broken directory");
    const flags = data.readUInt16LE(at + 8);
    const method = data.readUInt16LE(at + 10);
    const packed = data.readUInt32LE(at + 20);
    const nameLength = data.readUInt16LE(at + 28);
    const mode = data.readUInt32LE(at + 38) >>> 16;
    const local = data.readUInt32LE(at + 42);
    const name = data.toString("utf8", at + 46, at + 46 + nameLength);
    at += 46 + nameLength + data.readUInt16LE(at + 30) + data.readUInt16LE(at + 32);
    if (flags & 1) throw bad("encrypted files are not supported");
    if (method !== 0 && method !== 8) throw bad("unsupported compression");
    if (!safeName(name)) throw bad(`unsafe path ${name}`);
    if ((mode & 0o170000) === 0o120000) throw bad("symbolic links are not allowed");
    if (names.has(name)) throw bad(`duplicate path ${name}`);
    names.add(name);
    entries.push({
      name,
      directory: name.endsWith("/"),
      executable: (mode & 0o111) !== 0,
      read() {
        if (data.readUInt32LE(local) !== 0x04034b50) throw bad("broken entry");
        const start = local + 30 + data.readUInt16LE(local + 26) + data.readUInt16LE(local + 28);
        const body = data.subarray(start, start + packed);
        // The limit holds while inflating: the sizes written in the archive are not trusted.
        const bytes =
          method === 0 ? body : inflateRawSync(body, { maxOutputLength: Math.max(1, budget) });
        if (bytes.length > budget) throw bad("too large when unpacked");
        budget -= bytes.length;
        return bytes;
      },
    });
  }
  return entries;
}
