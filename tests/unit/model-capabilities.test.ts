import { expect, test } from "bun:test";
import { modelCapabilities } from "../../ui/src/lib/model-capabilities";

test("picker capabilities use declared input support and respect explicit overrides", () => {
  expect(
    modelCapabilities({
      reasoning: true,
      modalities: { input: ["image", "pdf", "audio", "video"] },
    }).map(({ label }) => label),
  ).toEqual(["Рассуждения", "Изображения", "PDF", "Аудио", "Видео"]);
  expect(
    modelCapabilities({
      vision: false,
      pdf: false,
      audio: false,
      video: false,
      modalities: { input: ["image", "pdf", "audio", "video"] },
    }),
  ).toEqual([]);
  expect(modelCapabilities({ modalities: { output: ["image", "audio"] } })).toEqual([]);
});
