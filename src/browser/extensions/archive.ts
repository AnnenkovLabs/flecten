import { mkdir, writeFile } from "node:fs/promises";
import { dirname } from "node:path";
import { inflateRawSync } from "node:zlib";
import { entryPath } from "../zip";

/** Unpacks a zip held in memory: the body of a CRX or XPI file. */

const END = 0x06054b50;
const CENTRAL = 0x02014b50;
const LOCAL = 0x04034b50;
const SYMLINK = 0o120000;
const TYPE_MASK = 0o170000;
const MAX_ENTRIES = 20_000;
const MAX_BYTES = 300 * 1024 * 1024;

function end(zip: Buffer): number {
  for (let at = zip.length - 22; at >= Math.max(0, zip.length - 22 - 65_535); at -= 1)
    if (zip.readUInt32LE(at) === END) return at;
  throw new Error("This is not a zip archive.");
}

/** `skip` drops entries by name before anything is written. */
export async function unpackArchive(
  zip: Buffer,
  target: string,
  skip: (name: string) => boolean = () => false,
): Promise<void> {
  const tail = end(zip);
  const count = zip.readUInt16LE(tail + 10);
  let cursor = zip.readUInt32LE(tail + 16);
  if (count > MAX_ENTRIES) throw new Error("The archive has too many files.");
  let total = 0;
  for (let index = 0; index < count; index += 1) {
    if (zip.readUInt32LE(cursor) !== CENTRAL) throw new Error("The archive is damaged.");
    const unix = zip.readUInt8(cursor + 5) === 3;
    const method = zip.readUInt16LE(cursor + 10);
    const crc = zip.readUInt32LE(cursor + 16);
    const packed = zip.readUInt32LE(cursor + 20);
    const size = zip.readUInt32LE(cursor + 24);
    const nameLength = zip.readUInt16LE(cursor + 28);
    const mode = unix ? zip.readUInt32LE(cursor + 38) >>> 16 : 0;
    const local = zip.readUInt32LE(cursor + 42);
    const name = zip.toString("utf8", cursor + 46, cursor + 46 + nameLength);
    cursor += 46 + nameLength + zip.readUInt16LE(cursor + 30) + zip.readUInt16LE(cursor + 32);
    if (name.endsWith("/") || skip(name)) continue;
    const path = entryPath(target, name);
    if ((mode & TYPE_MASK) === SYMLINK) throw new Error(`The archive holds a link: ${name}`);
    total += size;
    if (total > MAX_BYTES) throw new Error("The archive unpacks to more than 300 MB.");
    if (zip.readUInt32LE(local) !== LOCAL) throw new Error(`Damaged file in the archive: ${name}`);
    const start = local + 30 + zip.readUInt16LE(local + 26) + zip.readUInt16LE(local + 28);
    const body = zip.subarray(start, start + packed);
    if (method !== 0 && method !== 8) throw new Error(`Unsupported compression: ${name}`);
    const bytes = method === 8 ? inflateRawSync(body, { maxOutputLength: size + 1 }) : body;
    if (bytes.length !== size || Bun.hash.crc32(bytes) !== crc)
      throw new Error(`Damaged file in the archive: ${name}`);
    await mkdir(dirname(path), { recursive: true });
    await writeFile(path, bytes);
  }
}
