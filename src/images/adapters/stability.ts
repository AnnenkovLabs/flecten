import { z } from "zod";
import { decodeImage, each, readJson, send } from "../http";
import { whiteMask } from "../mask";
import { type ImageAdapter, ImageError, type ImageInput } from "../types";

const resultSchema = z.looseObject({
  image: z.string().nullish(),
  finish_reason: z.string().optional(),
});

function appendImage(form: FormData, field: string, image: ImageInput): void {
  form.append(
    field,
    new Blob([new Uint8Array(image.bytes)], { type: image.mediaType }),
    image.name,
  );
}

export const stability: ImageAdapter = async (request, service, context) => {
  const [input] = request.images;
  const { model } = request;
  if (request.images.length > 1)
    throw new ImageError("invalid", `${service.name} accepts one input image`);
  if (request.mask && !input)
    throw new ImageError(
      "invalid",
      `${service.name} does not accept a mask without an input image`,
    );
  if (model === "core" && input && !request.mask)
    throw new ImageError("invalid", `${service.name} does not accept input images for ${model}`);

  const mask = request.mask ? whiteMask(request.mask) : undefined;
  const sd3 = model !== "ultra" && model !== "core";
  const route = mask ? "edit/inpaint" : `generate/${sd3 ? "sd3" : model}`;
  const url = `${service.baseUrl}/stable-image/${route}`;
  const headers = {
    authorization: `Bearer ${service.apiKey ?? ""}`,
    accept: "application/json",
    ...service.headers,
  };

  const outcome = await each(context, request.count, async (index) => {
    const form = new FormData();
    form.append("prompt", request.prompt);
    form.append("output_format", "png");
    if (!mask && sd3 && model !== "sd3") form.append("model", model);
    if (input) {
      appendImage(form, "image", input);
      if (mask) appendImage(form, "mask", mask);
      else {
        form.append("strength", "0.6");
        if (sd3) form.append("mode", "image-to-image");
      }
    } else if (request.aspectRatio) form.append("aspect_ratio", request.aspectRatio);
    for (const [key, value] of Object.entries(request.extraBody ?? {}))
      form.append(key, typeof value === "object" ? JSON.stringify(value) : String(value));

    context.report({ index, stage: "drawing" });
    const response = await send(context, service, url, { method: "POST", headers, body: form });
    const result = resultSchema.safeParse(await readJson(service, response));
    if (!result.success)
      throw new ImageError("invalid", `${service.name} answered in an unexpected format`);
    if (result.data.finish_reason === "CONTENT_FILTERED")
      throw new ImageError("moderation", `${service.name}: ${result.data.finish_reason}`);
    if (!result.data.image) throw new ImageError("empty", `${service.name} returned no picture`);
    return decodeImage(result.data.image);
  });

  if (input && request.aspectRatio) outcome.notes.push(`${service.name} ignored aspectRatio.`);
  if (request.resolution) outcome.notes.push(`${service.name} ignored resolution.`);
  if (request.quality) outcome.notes.push(`${service.name} ignored quality.`);
  if (request.background) outcome.notes.push(`${service.name} ignored background.`);
  return outcome;
};
