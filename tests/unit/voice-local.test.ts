import { afterEach, expect, test } from "bun:test";
import { mkdtemp, rm, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { download } from "../../src/app/voice/install";
import { recommend } from "../../src/app/voice/models";
import { VoiceConfigSchema } from "../../src/config/voice";

const cleanups: (() => Promise<unknown>)[] = [];
afterEach(async () => {
  for (const cleanup of cleanups.splice(0).reverse()) await cleanup();
});

test("recommends by languages, memory and speed of the computer", () => {
  const card = {
    memory: 16e9,
    gpu: { name: "NVIDIA GeForce RTX 4060", memory: 8.5e9, integrated: false },
  };
  expect(recommend(card, ["ru", "uk", "en"])).toBe("parakeet-ultra");
  expect(recommend(card, ["en", "es"])).toBe("cohere-transcribe-2.0");
  // 6 GB leaves out Qwen, which also knows Thai and has the lower error.
  expect(recommend({ memory: 6e9 }, ["en", "th"])).toBe("whisper-large-v3");
  // Read speech alone would pick Whisper, which stumbles on live talk.
  expect(recommend(card, ["ru"])).toBe("parakeet-ultra");
  expect(recommend({ memory: 2e9 }, ["ja"])).toBe("cohere-transcribe-2.0-nano");
});

const content = Buffer.from("speech model ".repeat(1000));
const sha256 = new Bun.CryptoHasher("sha256").update(content).digest("hex");

/** Serves `content`; without a `Range` header it stops half way and stays open. */
async function server() {
  const ranges: (string | null)[] = [];
  const served = Bun.serve({
    port: 0,
    fetch(request) {
      const range = request.headers.get("range");
      ranges.push(range);
      if (range) {
        const from = Number(range.slice("bytes=".length, -1));
        return new Response(content.subarray(from), { status: 206 });
      }
      return new Response(
        new ReadableStream({
          start(controller) {
            controller.enqueue(content.subarray(0, content.length / 2));
          },
        }),
      );
    },
  });
  const folder = await mkdtemp(join(tmpdir(), "flecten-voice-download-"));
  cleanups.push(async () => served.stop(true));
  cleanups.push(() => rm(folder, { recursive: true, force: true }));
  return { url: `${served.url}model`, path: join(folder, "model.gguf"), ranges };
}

test("continues a cancelled download from the part it left", async () => {
  const { url, path, ranges } = await server();
  const cancel = new AbortController();
  const first = download(url, path, content.length, sha256, cancel.signal, () => cancel.abort());
  await expect(first).rejects.toThrow();
  const part = (await stat(`${path}.part`)).size;
  expect(part).toBeGreaterThan(0);

  await download(url, path, content.length, sha256, new AbortController().signal, () => {});
  expect(ranges).toEqual([null, `bytes=${part}-`]);
  expect(Buffer.from(await Bun.file(path).arrayBuffer()).equals(content)).toBe(true);
});

test("keeps the part when the connection closes early", async () => {
  const { path } = await server();
  const short = Bun.serve({ port: 0, fetch: () => new Response(content.subarray(0, 100)) });
  cleanups.push(async () => short.stop(true));
  const signal = new AbortController().signal;
  await expect(
    download(`${short.url}model`, path, content.length, sha256, signal, () => {}),
  ).rejects.toThrow("interrupted");
  expect((await stat(`${path}.part`)).size).toBe(100);
});

test("deletes a damaged download", async () => {
  const { url, path } = await server();
  await Bun.write(`${path}.part`, "x".repeat(10));
  const signal = new AbortController().signal;
  await expect(download(url, path, content.length, sha256, signal, () => {})).rejects.toThrow(
    "damaged",
  );
  expect(await Bun.file(`${path}.part`).exists()).toBe(false);
  expect(await Bun.file(path).exists()).toBe(false);
});

test("reads the removed engine names as the local engine", () => {
  for (const engine of ["vosk", "faster-whisper"]) {
    expect(VoiceConfigSchema.parse({ engine }).engine).toBe("local");
  }
});
