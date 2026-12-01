import type { RawRgbaImage } from "./image-codec";

/** Reads JPEG APP1/EXIF Orientation tag (1..8). Returns 1 (normal) when absent or invalid. */
export function jpegExifOrientation(bytes: Buffer): number {
  if (bytes.length < 12 || bytes.readUInt16BE(0) !== 0xffd8) return 1;
  let offset = 2;
  while (offset + 4 <= bytes.length) {
    if (bytes[offset] !== 0xff) return 1;
    const marker = bytes[offset + 1] ?? 0;
    if (marker === 0xda || marker === 0xd9) return 1;
    const size = bytes.readUInt16BE(offset + 2);
    if (size < 2 || offset + 2 + size > bytes.length) return 1;
    if (marker === 0xe1 && size >= 16) {
      const exifStart = offset + 4;
      if (bytes.toString("ascii", exifStart, exifStart + 6) === "Exif\0\0") {
        const tiff = exifStart + 6;
        const tiffEnd = offset + 2 + size;
        if (tiff + 8 > tiffEnd) return 1;
        const endian = bytes.toString("ascii", tiff, tiff + 2);
        const little = endian === "II";
        if (!little && endian !== "MM") return 1;
        const readU16 = (pos: number) =>
          little ? bytes.readUInt16LE(pos) : bytes.readUInt16BE(pos);
        const readU32 = (pos: number) =>
          little ? bytes.readUInt32LE(pos) : bytes.readUInt32BE(pos);
        if (readU16(tiff + 2) !== 42) return 1;
        const ifdOffset = readU32(tiff + 4);
        const ifd = tiff + ifdOffset;
        if (ifd + 2 > tiffEnd) return 1;
        const count = readU16(ifd);
        for (let i = 0; i < count; i++) {
          const entry = ifd + 2 + i * 12;
          if (entry + 12 > tiffEnd) break;
          if (readU16(entry) === 0x0112) {
            const value = readU16(entry + 8);
            return value >= 1 && value <= 8 ? value : 1;
          }
        }
        return 1;
      }
    }
    offset += 2 + size;
  }
  return 1;
}

export function orientedDimensions(
  width: number,
  height: number,
  orientation: number,
): [number, number] {
  return orientation >= 5 && orientation <= 8 ? [height, width] : [width, height];
}

/** Applies EXIF orientation (2..8) to an RGBA buffer so stripped-EXIF output stays upright. */
export function applyExifOrientation(image: RawRgbaImage, orientation: number): RawRgbaImage {
  if (orientation <= 1 || orientation > 8) return image;
  const { width, height, data } = image;
  const [outW, outH] = orientedDimensions(width, height, orientation);
  const out = new Uint8Array(outW * outH * 4);

  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      let dx = x;
      let dy = y;
      if (orientation === 2) {
        dx = width - 1 - x;
      } else if (orientation === 3) {
        dx = width - 1 - x;
        dy = height - 1 - y;
      } else if (orientation === 4) {
        dy = height - 1 - y;
      } else if (orientation === 5) {
        dx = y;
        dy = x;
      } else if (orientation === 6) {
        dx = height - 1 - y;
        dy = x;
      } else if (orientation === 7) {
        dx = height - 1 - y;
        dy = width - 1 - x;
      } else if (orientation === 8) {
        dx = y;
        dy = width - 1 - x;
      }
      const src = (y * width + x) * 4;
      const dst = (dy * outW + dx) * 4;
      out[dst] = data[src] ?? 0;
      out[dst + 1] = data[src + 1] ?? 0;
      out[dst + 2] = data[src + 2] ?? 0;
      out[dst + 3] = data[src + 3] ?? 255;
    }
  }
  return { width: outW, height: outH, data: out };
}
