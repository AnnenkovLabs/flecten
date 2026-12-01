import { describe, expect, test } from "bun:test";
import { deflateSync } from "node:zlib";
import jpeg from "jpeg-js";
import { defaultConfig } from "../../src/config/defaults";
import { ProviderConfigSchema } from "../../src/config/schema";
import { imageDimensions } from "../../src/core/media";
import type { ImagePart } from "../../src/core/types";
import { downscaleRgba } from "../../src/providers/image-codec";
import { jpegExifOrientation } from "../../src/providers/image-exif";
import {
  maxImageRawBytes,
  scaleImagePart,
  scaleRequestImages,
} from "../../src/providers/image-scale";
import {
  estimateImageTokens,
  targetImageSize,
  visionSizingProfile,
} from "../../src/providers/image-sizing";
import { createProvider } from "../../src/providers/registry";

const PNG_SIG = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);

function crc32(bytes: Uint8Array): number {
  let c = 0xffffffff;
  for (let i = 0; i < bytes.length; i++) {
    c ^= bytes[i] ?? 0;
    for (let k = 0; k < 8; k++) c = (c & 1) !== 0 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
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

function makePng(
  width: number,
  height: number,
  fill: [number, number, number] = [40, 120, 200],
): Buffer {
  const stride = width * 3;
  const raw = Buffer.alloc(height * (stride + 1));
  for (let y = 0; y < height; y++) {
    const row = y * (stride + 1);
    raw[row] = 0;
    for (let x = 0; x < width; x++) {
      raw[row + 1 + x * 3] = fill[0];
      raw[row + 2 + x * 3] = fill[1];
      raw[row + 3 + x * 3] = fill[2];
    }
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8;
  ihdr[9] = 2;
  return Buffer.concat([
    PNG_SIG,
    pngChunk("IHDR", ihdr),
    pngChunk("IDAT", deflateSync(raw)),
    pngChunk("IEND", Buffer.alloc(0)),
  ]);
}

function makeJpeg(width: number, height: number): Buffer {
  const data = new Uint8Array(width * height * 4);
  for (let i = 0; i < width * height; i++) {
    data[i * 4] = 180;
    data[i * 4 + 1] = 90;
    data[i * 4 + 2] = 45;
    data[i * 4 + 3] = 255;
  }
  return Buffer.from(jpeg.encode({ width, height, data }, 85).data);
}

describe("image-sizing", () => {
  test("classifies provider protocols and OpenAI model families", () => {
    expect(visionSizingProfile("openai-chat", "gpt-4o")).toBe("openai-tile");
    expect(visionSizingProfile("openai-chat", "gpt-4.1")).toBe("openai-tile");
    expect(visionSizingProfile("openai-responses", "gpt-5.2")).toBe("openai-patch");
    expect(visionSizingProfile("openai-chat", "openai/gpt-4.1-mini")).toBe("openai-patch");
    expect(visionSizingProfile("openai-chat", "o4-mini")).toBe("openai-patch");
    expect(visionSizingProfile("anthropic-messages", "claude-sonnet-4-6")).toBe("anthropic");
    expect(visionSizingProfile("gemini", "gemini-2.5-pro")).toBe("gemini");
  });

  test("snaps OpenAI 512px tile cliffs and respects 2048/768 ceilings", () => {
    // 540x540 would cost 4 tiles (765 tokens); snapping to 512x512 costs 1 tile (255 tokens).
    const cliff = targetImageSize(540, 540, "openai-chat", "gpt-4o");
    expect([cliff.width, cliff.height]).toEqual([512, 512]);
    expect(cliff.estimatedTokens).toBe(255);
    expect(cliff.estimatedTokens).toBeLessThan(estimateImageTokens(540, 540, "openai-tile"));

    // 1280x720 -> 1024x576 drops from 6 tiles (1105) to 4 tiles (765).
    const hd = targetImageSize(1280, 720, "openai-chat", "gpt-4o");
    expect([hd.width, hd.height]).toEqual([1024, 576]);
    expect(hd.estimatedTokens).toBe(765);

    // 1920x1080 scales short side to 768 -> 1365x768.
    const fhd = targetImageSize(1920, 1080, "openai-chat", "gpt-4o");
    expect([fhd.width, fhd.height]).toEqual([1365, 768]);

    // Already aligned 512x512 stays untouched.
    const exact = targetImageSize(512, 512, "openai-chat", "gpt-4o");
    expect([exact.width, exact.height]).toEqual([512, 512]);
  });

  test("aligns OpenAI 32px patch models to patch grid within 1536-patch budget", () => {
    const fhd = targetImageSize(1920, 1080, "openai-responses", "gpt-5.2");
    expect([fhd.width, fhd.height]).toEqual([1536, 864]);
    expect(fhd.width % 32).toBe(0);
    expect(fhd.height % 32).toBe(0);

    const square = targetImageSize(2000, 2000, "openai-chat", "gpt-4.1-mini");
    expect([square.width, square.height]).toEqual([1248, 1248]);
    expect(square.estimatedTokens).toBeLessThanOrEqual(1536);
  });

  test("aligns Anthropic images to 28px patches and 1092x1092 / 1568px budget", () => {
    const square = targetImageSize(2000, 2000, "anthropic-messages", "claude-sonnet-4-6");
    expect([square.width, square.height]).toEqual([1092, 1092]);
    expect(square.width % 28).toBe(0);
    expect(square.height % 28).toBe(0);

    const fhd = targetImageSize(1920, 1080, "anthropic-messages", "claude-sonnet-4-6");
    expect([fhd.width, fhd.height]).toEqual([1456, 812]);
    expect(fhd.width % 28).toBe(0);
    expect(fhd.height % 28).toBe(0);
  });

  test("snaps Gemini images to 768px tile boundaries to avoid wasted tiles", () => {
    // 1920x1080 normally takes 3x2 = 6 tiles (1548 tokens); 1365x768 takes 2x1 = 2 tiles (516 tokens).
    const fhd = targetImageSize(1920, 1080, "gemini", "gemini-2.5-pro");
    expect([fhd.width, fhd.height]).toEqual([1365, 768]);
    expect(fhd.estimatedTokens).toBe(516);

    // 900x600 snaps to 768x512 (1 tile = 258 tokens instead of 516).
    const mid = targetImageSize(900, 600, "gemini", "gemini-2.5-pro");
    expect([mid.width, mid.height]).toEqual([768, 512]);
    expect(mid.estimatedTokens).toBe(258);
  });

  test("never upscales or shrinks small images", () => {
    for (const protocol of ["openai-chat", "anthropic-messages", "gemini"] as const) {
      const tiny = targetImageSize(120, 80, protocol, "gpt-4o");
      expect([tiny.width, tiny.height]).toEqual([120, 80]);
    }
  });
});

describe("image-codec and image-scale", () => {
  test("area-averaging downscale blends colors cleanly", () => {
    // 2x2 image: left half black (0), right half white (200) -> 1x1 average = 100.
    const src = new Uint8Array([
      0, 0, 0, 255, 200, 200, 200, 255, 0, 0, 0, 255, 200, 200, 200, 255,
    ]);
    const out = downscaleRgba({ width: 2, height: 2, data: src }, 1, 1);
    expect([out.data[0], out.data[1], out.data[2], out.data[3]]).toEqual([100, 100, 100, 255]);
  });

  test("scales PNG and JPEG image parts and caches repeated calls", () => {
    const pngPart: ImagePart = {
      mediaType: "image/png",
      data: makePng(540, 540).toString("base64"),
      name: "shot.png",
    };
    const scaledPng = scaleImagePart(pngPart, "openai-chat", "gpt-4o");
    expect(scaledPng).not.toBe(pngPart);
    expect(scaledPng.estimatedTokens).toBe(255);
    expect(imageDimensions(Buffer.from(scaledPng.data, "base64"), "image/png")).toEqual([512, 512]);

    // Second call returns identical cached base64 for prompt-cache prefix stability.
    const cachedPng = scaleImagePart(pngPart, "openai-chat", "gpt-4o");
    expect(cachedPng.data).toBe(scaledPng.data);

    const jpegPart: ImagePart = {
      mediaType: "image/jpeg",
      data: makeJpeg(900, 600).toString("base64"),
      name: "photo.jpg",
    };
    const scaledJpeg = scaleImagePart(jpegPart, "gemini", "gemini-2.5-pro");
    expect(scaledJpeg.estimatedTokens).toBe(258);
    expect(imageDimensions(Buffer.from(scaledJpeg.data, "base64"), "image/jpeg")).toEqual([
      768, 512,
    ]);
  });

  test("passes through unsupported formats and malformed data safely", () => {
    const gif: ImagePart = { mediaType: "image/gif", data: "R0lGODlhAQABAAAAACw=" };
    expect(scaleImagePart(gif, "openai-chat", "gpt-4o")).toBe(gif);

    const broken: ImagePart = {
      mediaType: "image/png",
      data: Buffer.from([137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13]).toString("base64"),
    };
    expect(scaleImagePart(broken, "openai-chat", "gpt-4o")).toBe(broken);
  });

  test("provider registry auto-scales outbound request images without mutating caller parts", async () => {
    let seenUrl = "";
    const server = Bun.serve({
      port: 0,
      async fetch(request) {
        const body = (await request.json()) as {
          messages: Array<{ content: Array<{ type: string; image_url?: { url: string } }> }>;
        };
        const img = body.messages[1]?.content.find((part) => part.type === "image_url");
        seenUrl = img?.image_url?.url ?? "";
        return new Response(
          'data: {"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n',
          { headers: { "content-type": "text/event-stream" } },
        );
      },
    });
    try {
      const config = defaultConfig();
      config.provider = "local";
      config.model = "gpt-4o";
      config.providers.local = ProviderConfigSchema.parse({
        protocol: "openai-chat",
        baseUrl: `http://127.0.0.1:${server.port}/v1`,
        apiKey: "test-key",
        models: { "gpt-4o": { vision: true } },
      });
      const originalData = makePng(540, 540).toString("base64");
      const part: ImagePart = { mediaType: "image/png", data: originalData, name: "ui.png" };
      const { provider } = createProvider(config);

      for await (const _event of provider.stream(
        {
          model: "gpt-4o",
          system: "test",
          messages: [{ role: "user", content: "check", images: [part] }],
          tools: [],
          maxTokens: 64,
        },
        new AbortController().signal,
      )) {
        // drain stream
      }

      // Caller's original attachment stays intact.
      expect(part.data).toBe(originalData);
      // Outbound image was scaled to 512x512.
      expect(seenUrl.startsWith("data:image/png;base64,")).toBe(true);
      const sentBytes = Buffer.from(seenUrl.slice("data:image/png;base64,".length), "base64");
      expect(imageDimensions(sentBytes, "image/png")).toEqual([512, 512]);
    } finally {
      server.stop(true);
    }
  });

  test("scaleRequestImages returns same request reference when nothing needs scaling", () => {
    const request = {
      model: "gpt-4o",
      system: "test",
      messages: [
        {
          role: "user" as const,
          content: "hi",
          images: [{ mediaType: "image/png", data: makePng(100, 100).toString("base64") }],
        },
      ],
      tools: [],
      maxTokens: 64,
    };
    expect(scaleRequestImages(request, "openai-chat")).toBe(request);
  });

  test("corrects mismatched extension-based mediaType from magic bytes", () => {
    const jpegBytes = makeJpeg(120, 120);
    const mislabeled: ImagePart = {
      mediaType: "image/png",
      data: jpegBytes.toString("base64"),
      name: "actually-jpeg.png",
    };
    const fixed = scaleImagePart(mislabeled, "anthropic-messages", "claude-sonnet-4-6");
    expect(fixed.mediaType).toBe("image/jpeg");
  });

  test("applies JPEG EXIF orientation so rotated phone photos stay upright", () => {
    const base = makeJpeg(400, 200);
    // Insert an APP1 Exif segment with Orientation = 6 (90 deg CW) right after SOI (0xFFD8).
    const tiff = Buffer.alloc(26);
    tiff.write("II", 0, "ascii");
    tiff.writeUInt16LE(42, 2);
    tiff.writeUInt32LE(8, 4);
    tiff.writeUInt16LE(1, 8); // 1 IFD entry
    tiff.writeUInt16LE(0x0112, 10); // Orientation tag
    tiff.writeUInt16LE(3, 12); // SHORT
    tiff.writeUInt32LE(1, 14); // count
    tiff.writeUInt16LE(6, 18); // value = 6 (90 CW)
    const app1Payload = Buffer.concat([Buffer.from("Exif\0\0", "ascii"), tiff]);
    const app1Header = Buffer.alloc(4);
    app1Header[0] = 0xff;
    app1Header[1] = 0xe1;
    app1Header.writeUInt16BE(app1Payload.length + 2, 2);
    const rotated = Buffer.concat([base.subarray(0, 2), app1Header, app1Payload, base.subarray(2)]);

    expect(jpegExifOrientation(rotated)).toBe(6);
    const result = scaleImagePart(
      { mediaType: "image/jpeg", data: rotated.toString("base64"), name: "phone.jpg" },
      "openai-chat",
      "gpt-4o",
    );
    const outBytes = Buffer.from(result.data, "base64");
    expect(imageDimensions(outBytes, "image/jpeg")).toEqual([200, 400]);
  });

  test("decodes and scales 16-bit PNGs (macOS HDR/Retina screenshots)", () => {
    const width = 540;
    const height = 540;
    const stride = width * 6; // 16-bit RGB = 6 bytes/pixel
    const raw = Buffer.alloc(height * (stride + 1));
    for (let y = 0; y < height; y++) {
      const row = y * (stride + 1);
      raw[row] = 0;
      for (let x = 0; x < width; x++) {
        raw[row + 1 + x * 6] = 100;
        raw[row + 3 + x * 6] = 150;
        raw[row + 5 + x * 6] = 200;
      }
    }
    const ihdr = Buffer.alloc(13);
    ihdr.writeUInt32BE(width, 0);
    ihdr.writeUInt32BE(height, 4);
    ihdr[8] = 16;
    ihdr[9] = 2;
    const png16 = Buffer.concat([
      PNG_SIG,
      pngChunk("IHDR", ihdr),
      pngChunk("IDAT", deflateSync(raw)),
      pngChunk("IEND", Buffer.alloc(0)),
    ]);

    const scaled = scaleImagePart(
      { mediaType: "image/png", data: png16.toString("base64"), name: "retina16.png" },
      "openai-chat",
      "gpt-4o",
    );
    expect(imageDimensions(Buffer.from(scaled.data, "base64"), "image/png")).toEqual([512, 512]);
  });

  test("enforces byte ceiling via progressive JPEG fallback and updates mediaType", () => {
    expect(maxImageRawBytes("anthropic-messages")).toBe(3_750_000);
    // Build a noisy 300x300 PNG that compresses poorly as PNG, then force a tight 15 KB byte cap.
    const width = 300;
    const height = 300;
    const stride = width * 3;
    const raw = Buffer.alloc(height * (stride + 1));
    let seed = 1234567;
    for (let y = 0; y < height; y++) {
      const row = y * (stride + 1);
      raw[row] = 0;
      for (let x = 0; x < stride; x++) {
        seed = (seed * 1103515245 + 12345) & 0x7fffffff;
        raw[row + 1 + x] = (seed >>> 16) & 0xff;
      }
    }
    const ihdr = Buffer.alloc(13);
    ihdr.writeUInt32BE(width, 0);
    ihdr.writeUInt32BE(height, 4);
    ihdr[8] = 8;
    ihdr[9] = 2;
    const noisyPng = Buffer.concat([
      PNG_SIG,
      pngChunk("IHDR", ihdr),
      pngChunk("IDAT", deflateSync(raw)),
      pngChunk("IEND", Buffer.alloc(0)),
    ]);
    expect(noisyPng.length).toBeGreaterThan(15_000);

    const compressed = scaleImagePart(
      { mediaType: "image/png", data: noisyPng.toString("base64"), name: "noisy.png" },
      "anthropic-messages",
      "claude-sonnet-4-6",
      15_000,
    );
    expect(compressed.mediaType).toBe("image/jpeg");
    const outBytes = Buffer.from(compressed.data, "base64");
    expect(outBytes.length).toBeLessThanOrEqual(15_000);
  });

  test("handles extreme aspect-ratio scrolling screenshots cleanly", () => {
    const tall = targetImageSize(1280, 10000, "anthropic-messages", "claude-sonnet-4-6");
    expect(tall.height).toBeLessThanOrEqual(1568);
    expect(tall.width).toBeGreaterThanOrEqual(1);
  });
});
