import { describe, expect, test } from "bun:test";
import {
  imageModelId,
  moveImageModel,
  newImageServiceId,
  reusableImageProvider,
} from "../../ui/src/lib/settings/images";
import { cleanSettings, emptyProvider } from "../../ui/src/lib/settings-utils";
import type { HarnessSettings } from "../../ui/src/lib/types";

const model = (id: string) => ({ id, service: "openai", model: id, useWhen: "" });

describe("image generation settings", () => {
  test("model and service names are valid, readable and unique", () => {
    expect(imageModelId("black-forest-labs/FLUX 2 [pro]", [])).toBe("flux-2--pro");
    expect(imageModelId("x/gpt-image", [model("gpt-image"), model("gpt-image-2")])).toBe(
      "gpt-image-3",
    );
    expect(imageModelId("///", [])).toBe("image");
    const long = imageModelId("a".repeat(80), [model("a".repeat(64))]);
    expect(long).toBe(`${"a".repeat(62)}-2`);
    expect(newImageServiceId("OpenAI", {})).toBe("openai-2");
  });

  test("moving swaps neighbours and stops at the ends", () => {
    const models = [model("a"), model("b")];
    moveImageModel(models, 0, -1);
    moveImageModel(models, 1, 1);
    expect(models.map((entry) => entry.id)).toEqual(["a", "b"]);
    moveImageModel(models, 1, -1);
    expect(models.map((entry) => entry.id)).toEqual(["b", "a"]);
  });

  test("cleaning drops empty strings and an empty section", () => {
    const settings = (images: HarnessSettings["images"]) =>
      ({ providers: {}, webSearch: undefined, images }) as unknown as HarnessSettings;
    const cleaned = cleanSettings(
      settings({
        services: { openai: { headers: {}, apiKey: "", baseUrl: " ", proxy: "" } },
        models: [],
      }),
    );
    expect(cleaned.images?.services.openai).toEqual({ headers: {} });
    expect(cleanSettings(settings({ services: {}, models: [] })).images).toBeUndefined();
  });

  test("offers a chat provider's key only where it belongs", () => {
    const providers = {
      work: emptyProvider("openai-responses", "https://api.openai.com/v1"),
      google: emptyProvider("gemini", "https://proxy.example.com/v1beta"),
    };
    expect(reusableImageProvider("openai", providers)?.id).toBe("work");
    expect(reusableImageProvider("google", providers)?.id).toBe("google");
    expect(reusableImageProvider("xai", providers)).toBeUndefined();
    expect(reusableImageProvider("azure", providers)).toBeUndefined();
    expect(reusableImageProvider("comfyui", providers)).toBeUndefined();
  });
});
