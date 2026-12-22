import { z } from "zod";
import { frameSize } from "../frame";
import { cancellable, decodeImage, postJson, readJson, send, sleep } from "../http";
import { whiteMask } from "../mask";
import { type ImageAdapter, type ImageContext, ImageError, type ImageService } from "../types";

const resultSchema = z.looseObject({ images: z.array(z.string()).optional() });
const progressSchema = z.looseObject({
  progress: z.number().optional(),
  current_image: z.string().nullish(),
});

async function watchProgress(
  service: ImageService,
  context: ImageContext,
  headers: Record<string, string>,
  signal: AbortSignal,
): Promise<void> {
  const url = `${service.baseUrl}/sdapi/v1/progress?skip_current_image=false`;
  while (!signal.aborted) {
    try {
      await sleep(1_000, signal);
      const response = await send(context, service, url, { headers });
      const parsed = progressSchema.safeParse(await readJson(service, response));
      if (!parsed.success || signal.aborted) continue;
      const { progress, current_image } = parsed.data;
      context.report({
        index: 0,
        stage: "drawing",
        progress: progress === undefined ? undefined : Math.min(1, Math.max(0, progress)),
        preview: current_image ? Buffer.from(current_image, "base64") : undefined,
      });
    } catch {
      // Progress is optional and does not affect the generation request.
    }
  }
}

export const automatic1111: ImageAdapter = async (request, service, context) => {
  const [input] = request.images;
  if (request.images.length > 1)
    throw new ImageError("invalid", `${service.name} accepts one input image`);
  if (request.mask && !input)
    throw new ImageError(
      "invalid",
      `${service.name} does not accept a mask without an input image`,
    );

  const body: Record<string, unknown> = {
    prompt: request.prompt,
    ...frameSize(request.aspectRatio, request.resolution),
    steps: 25,
    batch_size: request.count,
    override_settings_restore_afterwards: false,
  };
  if (request.model !== "default") body.override_settings = { sd_model_checkpoint: request.model };
  if (input) {
    body.init_images = [input.bytes.toString("base64")];
    body.denoising_strength = 0.6;
    if (request.mask) {
      body.mask = whiteMask(request.mask).bytes.toString("base64");
      body.inpainting_mask_invert = 0;
    }
  }

  const headers = {
    ...(service.apiKey
      ? { authorization: `Basic ${Buffer.from(service.apiKey).toString("base64")}` }
      : {}),
    ...service.headers,
  };
  const route = input ? "img2img" : "txt2img";
  const url = `${service.baseUrl}/sdapi/v1/${route}`;
  return cancellable(
    context,
    () => context.cancel(`${service.baseUrl}/sdapi/v1/interrupt`, { method: "POST", headers }),
    async () => {
      const finished = new AbortController();
      const signal = AbortSignal.any([finished.signal, context.signal]);
      void watchProgress(service, context, headers, signal);
      let result: ReturnType<typeof resultSchema.safeParse>;
      try {
        for (let index = 0; index < request.count; index += 1)
          context.report({ index, stage: "drawing" });
        result = resultSchema.safeParse(
          await postJson(context, service, url, headers, { ...body, ...request.extraBody }),
        );
      } finally {
        finished.abort();
      }
      if (!result.success)
        throw new ImageError("invalid", `${service.name} answered in an unexpected format`);
      if (!result.data.images?.length)
        throw new ImageError("empty", `${service.name} returned no picture`);
      const images = result.data.images.slice(0, request.count).map(decodeImage);
      const notes: string[] = [];
      if (request.quality) notes.push(`${service.name} ignored quality.`);
      if (request.background) notes.push(`${service.name} ignored background.`);
      return { images, notes };
    },
  );
};
