import { z } from "zod";
import description from "../../../prompts/tool-description-generate-image.md" with { type: "text" };
import {
  IMAGE_ASPECT_RATIOS,
  type ImageModelConfig,
  MAX_IMAGES_PER_CALL,
} from "../../../shared/image-generation";

const MAX_INPUT_IMAGES = 8;

/** The configured models in the person's order, with their own words on when to use each. */
function modelGuide(models: readonly ImageModelConfig[]): string {
  const lines = models.map((model, index) => {
    const when = model.useWhen.trim().split("\n").join(" ");
    return `- \`${model.id}\`${index === 0 ? " (default)" : ""}${when ? `: ${when}` : ""}`;
  });
  return `## Models\n\nThe user set up these models and wrote when to use each. Pick the one whose description fits the request, otherwise leave model out to use the default.\n\n${lines.join("\n")}`;
}

export function generateImageSpec(models: readonly [ImageModelConfig, ...ImageModelConfig[]]) {
  return {
    name: "generate_image",
    description: `${description.trim()}\n\n${modelGuide(models)}`,
    schema: z
      .object({
        prompt: z.string().trim().min(1).max(32_000).describe("Full description of the picture"),
        model: z
          .enum(models.map((model) => model.id) as [string, ...string[]])
          .optional()
          .describe("Image model from the list above"),
        images: z
          .array(z.string().min(1))
          .max(MAX_INPUT_IMAGES)
          .optional()
          .describe("Paths of existing pictures to change, combine or follow as a reference"),
        mask: z
          .string()
          .min(1)
          .optional()
          .describe(
            "Path of a PNG the size of the first picture, transparent where it may change. Only some models accept one",
          ),
        aspectRatio: z.enum(IMAGE_ASPECT_RATIOS).optional().describe("Shape of the picture"),
        resolution: z.enum(["1K", "2K", "4K"]).optional().describe("Higher costs more"),
        quality: z.enum(["low", "medium", "high"]).optional().describe("Higher costs more"),
        background: z.enum(["transparent", "opaque"]).optional(),
        count: z
          .number()
          .int()
          .min(1)
          .max(MAX_IMAGES_PER_CALL)
          .optional()
          .describe("Variants of the same picture, 1 by default"),
        path: z
          .string()
          .min(1)
          .optional()
          .describe(
            "Where to save, relative to the project or absolute. The extension follows the format the service returns",
          ),
        why: z.string().optional().describe("Reason for saving outside the project"),
      })
      .strict(),
  };
}

export type GenerateImageArgs = z.infer<ReturnType<typeof generateImageSpec>["schema"]>;
