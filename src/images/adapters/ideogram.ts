import { z } from "zod";
import { frameSize } from "../frame";
import { download, postJson, readJson, send } from "../http";
import { whiteMask } from "../mask";
import { type ImageAdapter, ImageError, type ImageInput } from "../types";

const resultSchema = z.looseObject({
  data: z
    .array(z.looseObject({ url: z.string().nullish(), is_image_safe: z.boolean().optional() }))
    .optional(),
});

function appendImage(form: FormData, field: string, image: ImageInput): void {
  form.append(
    field,
    new Blob([new Uint8Array(image.bytes)], { type: image.mediaType }),
    image.name,
  );
}

export const ideogram: ImageAdapter = async (request, service, context) => {
  const headers = { "api-key": service.apiKey ?? "", ...service.headers };
  const { aspectRatio, resolution, quality } = request;
  const notes: string[] = [];
  const [first, ...references] = request.images;
  if (request.mask && !first)
    throw new ImageError(
      "invalid",
      `${service.name} does not accept a mask without an input image`,
    );
  if (request.background) notes.push(`${service.name} ignored background.`);

  for (let index = 0; index < request.count; index += 1)
    context.report({ index, stage: "drawing" });
  let answer: unknown;
  if (first) {
    if (aspectRatio) notes.push(`${service.name} ignored aspectRatio.`);
    if (resolution) notes.push(`${service.name} ignored resolution.`);
    if (quality) notes.push(`${service.name} ignored quality.`);

    const form = new FormData();
    form.append("prompt", request.prompt);
    form.append("num_images", String(request.count));
    appendImage(form, "image", first);
    for (const image of references) appendImage(form, "reference_images", image);
    if (request.mask) appendImage(form, "mask", whiteMask(request.mask));
    for (const [key, value] of Object.entries(request.extraBody ?? {}))
      form.append(key, typeof value === "object" ? JSON.stringify(value) : String(value));
    const response = await send(
      context,
      service,
      `${service.baseUrl}/image/precise-edit/${request.model}`,
      { method: "POST", headers, body: form },
    );
    answer = await readJson(service, response);
  } else {
    const body: Record<string, unknown> = { prompt: request.prompt, num_images: request.count };
    if (aspectRatio || resolution) {
      const { width, height } = frameSize(aspectRatio, resolution);
      body.size = `${width}x${height}`;
    }
    if (quality) body.quality = quality;
    answer = await postJson(
      context,
      service,
      `${service.baseUrl}/image/generate/${request.model}`,
      headers,
      { ...body, ...request.extraBody },
    );
  }

  const result = resultSchema.safeParse(answer);
  if (!result.success)
    throw new ImageError("invalid", `${service.name} answered in an unexpected format`);
  const links: string[] = [];
  let refused = false;
  for (const { url, is_image_safe } of result.data.data ?? []) {
    if (is_image_safe === false) {
      refused = true;
      notes.push(`One picture was refused by ${service.name}.`);
    } else if (url) links.push(url);
  }
  if (!links.length) {
    if (refused) throw new ImageError("moderation", `${service.name} refused the pictures`);
    throw new ImageError("empty", `${service.name} returned no picture`);
  }
  const images = await Promise.all(links.map((url) => download(context, service, url)));
  return { images, notes };
};
