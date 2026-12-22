import { z } from "zod";
import { isObject } from "../../util/json";
import { ImageError } from "../types";

const workflowSchema = z.record(
  z.string(),
  z.looseObject({ class_type: z.string(), inputs: z.record(z.string(), z.unknown()) }),
);

export function comfyGraph(input: {
  workflow?: string;
  model: string;
  prompt: string;
  width: number;
  height: number;
  seed: number;
  images: string[];
}): Record<string, unknown> {
  const { workflow, model, prompt, width, height, seed, images } = input;
  if (workflow !== undefined) {
    let value: unknown;
    try {
      value = JSON.parse(workflow);
    } catch {
      throw new ImageError("invalid", "The ComfyUI workflow must be exported in API format");
    }
    const parsed = workflowSchema.safeParse(value);
    if (!parsed.success)
      throw new ImageError("invalid", "The ComfyUI workflow must be exported in API format");

    const numbers = { "{{width}}": width, "{{height}}": height, "{{seed}}": seed };
    const replacements = [
      ["{{model}}", model],
      ["{{image}}", images[0] ?? ""],
      ["{{image2}}", images[1] ?? ""],
      ["{{image3}}", images[2] ?? ""],
      ["{{prompt}}", prompt],
    ] as const;
    let foundPrompt = false;
    let foundImage = false;

    function fill(value: unknown): unknown {
      if (typeof value === "string") {
        if (Object.hasOwn(numbers, value)) return numbers[value as keyof typeof numbers];
        if (value.includes("{{prompt}}")) foundPrompt = true;
        if (value.includes("{{image}}")) foundImage = true;
        return replacements.reduce<string>(
          (text, [placeholder, replacement]) => text.split(placeholder).join(replacement),
          value,
        );
      }
      if (Array.isArray(value)) return value.map(fill);
      if (isObject(value))
        return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, fill(item)]));
      return value;
    }

    const graph = Object.fromEntries(
      Object.entries(parsed.data).map(([id, node]) => [id, { ...node, inputs: fill(node.inputs) }]),
    );
    if (!foundPrompt)
      throw new ImageError(
        "invalid",
        "Put {{prompt}} into the ComfyUI workflow where the prompt belongs",
      );
    if (images.length && !foundImage)
      throw new ImageError(
        "invalid",
        "Put {{image}} into the ComfyUI workflow to use input images",
      );
    return graph;
  }

  if (images.length) throw new ImageError("invalid", "ComfyUI needs a workflow for input images");
  return {
    "1": { class_type: "CheckpointLoaderSimple", inputs: { ckpt_name: model } },
    "2": { class_type: "CLIPTextEncode", inputs: { text: prompt, clip: ["1", 1] } },
    "3": { class_type: "CLIPTextEncode", inputs: { text: "", clip: ["1", 1] } },
    "4": { class_type: "EmptyLatentImage", inputs: { width, height, batch_size: 1 } },
    "5": {
      class_type: "KSampler",
      inputs: {
        seed,
        steps: 25,
        cfg: 7,
        sampler_name: "euler",
        scheduler: "normal",
        denoise: 1,
        model: ["1", 0],
        positive: ["2", 0],
        negative: ["3", 0],
        latent_image: ["4", 0],
      },
    },
    "6": { class_type: "VAEDecode", inputs: { samples: ["5", 0], vae: ["1", 2] } },
    "7": { class_type: "SaveImage", inputs: { filename_prefix: "flecten", images: ["6", 0] } },
  };
}
