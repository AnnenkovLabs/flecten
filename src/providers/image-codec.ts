import { deflateSync, inflateSync } from "node:zlib";
import jpeg from "jpeg-js";
import { applyExifOrientation, jpegExifOrientation } from "./image-exif";

export interface RawRgbaImage {
  readonly width: number;
  readonly height: number;
  readonly data: Uint8Array;
}

export interface EncodedImage {
  readonly bytes: Buffer;
  readonly mediaType: "image/png" | "image/jpeg";
}

const PNG_SIGNATURE = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
const JPEG_QUALITIES = [85, 75, 65, 55] as const;
/** Cap decoded pixel buffer (~64 MP = 256 MiB RGBA) to guard against decompression bombs. */
const MAX_DECODED_PIXELS = 64_000_000;

const CRC_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let i = 0; i < 256; i++) {
    let c = i;
    for (let k = 0; k < 8; k++) c = (c & 1) !== 0 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    table[i] = c >>> 0;
  }
  return table;
})();

function crc32(bytes: Uint8Array): number {
  let c = 0xffffffff;
  for (let i = 0; i < bytes.length; i++) {
    c = (CRC_TABLE[(c ^ (bytes[i] ?? 0)) & 0xff] ?? 0) ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type: string, data: Uint8Array): Buffer {
  const chunk = Buffer.alloc(12 + data.length);
  chunk.writeUInt32BE(data.length, 0);
  chunk.write(type, 4, 4, "ascii");
  chunk.set(data, 8);
  chunk.writeUInt32BE(crc32(chunk.subarray(4, 8 + data.length)), 8 + data.length);
  return chunk;
}

function paeth(a: number, b: number, c: number): number {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  if (pa <= pb && pa <= pc) return a;
  return pb <= pc ? b : c;
}

function decodePng(bytes: Buffer): RawRgbaImage | undefined {
  if (bytes.length < 33 || !bytes.subarray(0, 8).equals(PNG_SIGNATURE)) return undefined;
  let width = 0;
  let height = 0;
  let bitDepth = 0;
  let colorType = 0;
  let interlace = 0;
  let palette: Buffer | undefined;
  let trns: Buffer | undefined;
  const idat: Buffer[] = [];

  for (let offset = 8; offset + 12 <= bytes.length; ) {
    const length = bytes.readUInt32BE(offset);
    if (offset + 12 + length > bytes.length) return undefined;
    const type = bytes.toString("ascii", offset + 4, offset + 8);
    const chunk = bytes.subarray(offset + 8, offset + 8 + length);
    offset += 12 + length;

    if (type === "IHDR") {
      if (length < 13) return undefined;
      width = chunk.readUInt32BE(0);
      height = chunk.readUInt32BE(4);
      bitDepth = chunk[8] ?? 0;
      colorType = chunk[9] ?? 0;
      interlace = chunk[12] ?? 0;
    } else if (type === "PLTE") palette = chunk;
    else if (type === "tRNS") trns = chunk;
    else if (type === "IDAT") idat.push(chunk);
    else if (type === "IEND") break;
  }

  // ponytail: interlaced Adam7 and sub-8-bit PNGs pass through; 8-bit and 16-bit (macOS HDR) decode here.
  if (width <= 0 || height <= 0 || width * height > MAX_DECODED_PIXELS) return undefined;
  if ((bitDepth !== 8 && bitDepth !== 16) || interlace !== 0 || idat.length === 0) return undefined;
  if (colorType === 3 && (bitDepth !== 8 || !palette)) return undefined;

  const channels =
    colorType === 0 || colorType === 3
      ? 1
      : colorType === 2
        ? 3
        : colorType === 4
          ? 2
          : colorType === 6
            ? 4
            : 0;
  if (channels === 0) return undefined;

  const bytesPerSample = bitDepth === 16 ? 2 : 1;
  const bpp = channels * bytesPerSample;
  const stride = width * bpp;
  const raw = inflateSync(Buffer.concat(idat));
  if (raw.length < height * (stride + 1)) return undefined;

  const recon = new Uint8Array(height * stride);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)] ?? 0;
    const srcRow = y * (stride + 1) + 1;
    const dstRow = y * stride;
    const prevRow = (y - 1) * stride;
    for (let x = 0; x < stride; x++) {
      const value = raw[srcRow + x] ?? 0;
      const left = x >= bpp ? (recon[dstRow + x - bpp] ?? 0) : 0;
      const up = y > 0 ? (recon[prevRow + x] ?? 0) : 0;
      const upLeft = x >= bpp && y > 0 ? (recon[prevRow + x - bpp] ?? 0) : 0;
      let decoded = value;
      if (filter === 1) decoded = (value + left) & 0xff;
      else if (filter === 2) decoded = (value + up) & 0xff;
      else if (filter === 3) decoded = (value + ((left + up) >> 1)) & 0xff;
      else if (filter === 4) decoded = (value + paeth(left, up, upLeft)) & 0xff;
      else if (filter !== 0) return undefined;
      recon[dstRow + x] = decoded;
    }
  }

  const rgba = new Uint8Array(width * height * 4);
  const sample = (pixelIdx: number, channel: number): number =>
    recon[pixelIdx * bpp + channel * bytesPerSample] ?? 0;
  for (let i = 0; i < width * height; i++) {
    const out = i * 4;
    if (colorType === 6) {
      rgba[out] = sample(i, 0);
      rgba[out + 1] = sample(i, 1);
      rgba[out + 2] = sample(i, 2);
      rgba[out + 3] = sample(i, 3);
    } else if (colorType === 2) {
      rgba[out] = sample(i, 0);
      rgba[out + 1] = sample(i, 1);
      rgba[out + 2] = sample(i, 2);
      rgba[out + 3] = 255;
    } else if (colorType === 0) {
      const gray = sample(i, 0);
      rgba[out] = gray;
      rgba[out + 1] = gray;
      rgba[out + 2] = gray;
      rgba[out + 3] = 255;
    } else if (colorType === 4) {
      const gray = sample(i, 0);
      rgba[out] = gray;
      rgba[out + 1] = gray;
      rgba[out + 2] = gray;
      rgba[out + 3] = sample(i, 1);
    } else if (palette) {
      const idx = recon[i] ?? 0;
      rgba[out] = palette[idx * 3] ?? 0;
      rgba[out + 1] = palette[idx * 3 + 1] ?? 0;
      rgba[out + 2] = palette[idx * 3 + 2] ?? 0;
      rgba[out + 3] = trns && idx < trns.length ? (trns[idx] ?? 255) : 255;
    }
  }
  return { width, height, data: rgba };
}

export function encodePng(image: RawRgbaImage): Buffer {
  const { width, height, data } = image;
  let hasAlpha = false;
  for (let i = 3; i < data.length; i += 4) {
    if (data[i] !== 255) {
      hasAlpha = true;
      break;
    }
  }
  const bpp = hasAlpha ? 4 : 3;
  const stride = width * bpp;
  const raw = Buffer.alloc(height * (stride + 1));
  const row = new Uint8Array(stride);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const src = (y * width + x) * 4;
      const dst = x * bpp;
      row[dst] = data[src] ?? 0;
      row[dst + 1] = data[src + 1] ?? 0;
      row[dst + 2] = data[src + 2] ?? 0;
      if (hasAlpha) row[dst + 3] = data[src + 3] ?? 255;
    }
    const dstRow = y * (stride + 1);
    // Sub filter (type 1) shrinks UI screenshots with flat regions by 20-40%.
    raw[dstRow] = 1;
    for (let x = 0; x < stride; x++) {
      const left = x >= bpp ? (row[x - bpp] ?? 0) : 0;
      raw[dstRow + 1 + x] = ((row[x] ?? 0) - left) & 0xff;
    }
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8;
  ihdr[9] = hasAlpha ? 6 : 2;
  return Buffer.concat([
    PNG_SIGNATURE,
    pngChunk("IHDR", ihdr),
    pngChunk("IDAT", deflateSync(raw, { level: 6 })),
    pngChunk("IEND", Buffer.alloc(0)),
  ]);
}

/** Composites semi-transparent pixels onto white before JPEG encoding so alpha never turns black. */
function encodeJpeg(image: RawRgbaImage, quality: number): Buffer {
  const { width, height, data } = image;
  let hasAlpha = false;
  for (let i = 3; i < data.length; i += 4) {
    if (data[i] !== 255) {
      hasAlpha = true;
      break;
    }
  }
  let pixels = data;
  if (hasAlpha) {
    pixels = new Uint8Array(data.length);
    for (let i = 0; i < data.length; i += 4) {
      const alpha = (data[i + 3] ?? 255) / 255;
      const inv = 1 - alpha;
      pixels[i] = Math.round((data[i] ?? 0) * alpha + 255 * inv);
      pixels[i + 1] = Math.round((data[i + 1] ?? 0) * alpha + 255 * inv);
      pixels[i + 2] = Math.round((data[i + 2] ?? 0) * alpha + 255 * inv);
      pixels[i + 3] = 255;
    }
  }
  return Buffer.from(jpeg.encode({ width, height, data: pixels }, quality).data);
}

/** Area-averaging downscaler: integrates exact fractional pixel coverage for crisp text and photos. */
export function downscaleRgba(
  image: RawRgbaImage,
  targetWidth: number,
  targetHeight: number,
): RawRgbaImage {
  const { width: srcW, height: srcH, data: src } = image;
  if (srcW === targetWidth && srcH === targetHeight) return image;
  const dst = new Uint8Array(targetWidth * targetHeight * 4);
  const scaleX = srcW / targetWidth;
  const scaleY = srcH / targetHeight;

  for (let dy = 0; dy < targetHeight; dy++) {
    const sy0 = dy * scaleY;
    const sy1 = Math.min(srcH, (dy + 1) * scaleY);
    const iy0 = Math.floor(sy0);
    const iy1 = Math.min(srcH - 1, Math.ceil(sy1) - 1);

    for (let dx = 0; dx < targetWidth; dx++) {
      const sx0 = dx * scaleX;
      const sx1 = Math.min(srcW, (dx + 1) * scaleX);
      const ix0 = Math.floor(sx0);
      const ix1 = Math.min(srcW - 1, Math.ceil(sx1) - 1);

      let r = 0;
      let g = 0;
      let b = 0;
      let a = 0;
      let weightSum = 0;

      for (let sy = iy0; sy <= iy1; sy++) {
        const wy = Math.min(sy1, sy + 1) - Math.max(sy0, sy);
        const rowOffset = sy * srcW;
        for (let sx = ix0; sx <= ix1; sx++) {
          const wx = Math.min(sx1, sx + 1) - Math.max(sx0, sx);
          const w = wx * wy;
          const idx = (rowOffset + sx) * 4;
          r += (src[idx] ?? 0) * w;
          g += (src[idx + 1] ?? 0) * w;
          b += (src[idx + 2] ?? 0) * w;
          a += (src[idx + 3] ?? 255) * w;
          weightSum += w;
        }
      }

      const out = (dy * targetWidth + dx) * 4;
      const inv = weightSum > 0 ? 1 / weightSum : 1;
      dst[out] = Math.round(r * inv);
      dst[out + 1] = Math.round(g * inv);
      dst[out + 2] = Math.round(b * inv);
      dst[out + 3] = Math.round(a * inv);
    }
  }
  return { width: targetWidth, height: targetHeight, data: dst };
}

export function decodeEncodedImage(bytes: Buffer, mediaType: string): RawRgbaImage | undefined {
  if (mediaType === "image/png") return decodePng(bytes);
  if (mediaType === "image/jpeg") {
    const orientation = jpegExifOrientation(bytes);
    const decoded = jpeg.decode(bytes, {
      useTArray: true,
      formatAsRGBA: true,
      maxMemoryUsageInMB: 256,
      maxResolutionInMP: 64,
    });
    if (decoded.width <= 0 || decoded.height <= 0) return undefined;
    return applyExifOrientation(
      { width: decoded.width, height: decoded.height, data: decoded.data },
      orientation,
    );
  }
  // ponytail: WebP/AVIF/GIF pass through untouched to avoid flattening animated GIFs
  // or adding native codecs; add a lightweight WASM codec if WebP traffic grows.
  return undefined;
}

/**
 * Decodes PNG/JPEG (applying EXIF orientation), downscales with area averaging, and enforces
 * the provider byte ceiling (falling back to progressive JPEG quality/scale steps when needed).
 */
export function resizeEncodedImage(
  bytes: Buffer,
  mediaType: "image/png" | "image/jpeg",
  targetWidth: number,
  targetHeight: number,
  maxBytes: number,
): EncodedImage | undefined {
  try {
    const decoded = decodeEncodedImage(bytes, mediaType);
    if (!decoded) return undefined;
    let current = downscaleRgba(decoded, targetWidth, targetHeight);

    if (mediaType === "image/png") {
      const png = encodePng(current);
      if (png.length <= maxBytes) return { bytes: png, mediaType: "image/png" };
    }

    // Fit within byte budget via JPEG quality steps, then gentle dimension reduction if still over.
    for (let attempt = 0; attempt < 4; attempt++) {
      for (const quality of JPEG_QUALITIES) {
        const jpg = encodeJpeg(current, quality);
        if (jpg.length <= maxBytes) return { bytes: jpg, mediaType: "image/jpeg" };
      }
      const nextW = Math.max(1, Math.round(current.width * 0.85));
      const nextH = Math.max(1, Math.round(current.height * 0.85));
      if (nextW === current.width && nextH === current.height) break;
      current = downscaleRgba(current, nextW, nextH);
    }
    return undefined;
  } catch {
    return undefined;
  }
}
