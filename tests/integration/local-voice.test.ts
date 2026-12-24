import { expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createHandlers } from "../../src/app/server-handlers";
import { createAppService } from "../../src/app/service";

// Opt in with a prepared cache and public WAV. Ordinary tests never download models.
test.skipIf(!process.env.FLECTEN_VOICE_SMOKE_AUDIO || !process.env.FLECTEN_VOICE_HOME)(
  "the installed local engine transcribes real audio through the app",
  async () => {
    const audio = Buffer.from(
      await Bun.file(process.env.FLECTEN_VOICE_SMOKE_AUDIO ?? "").arrayBuffer(),
    ).toString("base64");
    const cwd = await mkdtemp(join(tmpdir(), "flecten-local-speech-"));
    await Bun.write(
      join(cwd, "flecten.config.json"),
      JSON.stringify({
        useDefaults: false,
        provider: "offline",
        model: "unused",
        providers: { offline: { protocol: "openai-chat", baseUrl: "http://127.0.0.1:1/v1" } },
        catalog: { autoRefresh: false },
        voice: {
          engine: "local",
          language: "auto",
          local: { model: process.env.FLECTEN_VOICE_SMOKE_MODEL ?? "parakeet-ultra" },
        },
      }),
    );
    const app = await createAppService(cwd);
    try {
      const handlers = createHandlers(app, () => undefined);
      const status = await handlers["voice.status"]({ type: "voice.status" });
      expect(status).toMatchObject({ voice: { engine: "local" } });
      const result = await handlers["voice.transcribe"]({
        type: "voice.transcribe",
        id: crypto.randomUUID(),
        mimeType: "audio/wav",
        audio,
      });
      expect(result).toHaveProperty("text");
      expect((result as { text: string }).text.length).toBeGreaterThan(5);
      expect((await app.listSessions()).length).toBe(0);
    } finally {
      await app.dispose();
      await rm(cwd, { recursive: true, force: true });
    }
  },
  90_000,
);
