import { z } from "zod";
import { frameSize } from "../frame";
import {
  cancellable,
  download,
  failureOf,
  poll,
  postJson,
  readJson,
  sameHost,
  send,
} from "../http";
import { whiteMask } from "../mask";
import { type ImageAdapter, ImageError, type ImageInput } from "../types";

const jobSchema = z.looseObject({
  request_id: z.string(),
  status_url: z.url(),
  response_url: z.url(),
  cancel_url: z.url(),
});
const statusSchema = z.looseObject({
  status: z.enum(["IN_QUEUE", "IN_PROGRESS", "COMPLETED"]),
  error: z.unknown().optional(),
});
const pictureSchema = z.looseObject({ url: z.string() });
const resultSchema = z.looseObject({
  images: z.array(pictureSchema).optional(),
  image: pictureSchema.optional(),
});

function dataUri(image: ImageInput): string {
  return `data:${image.mediaType};base64,${image.bytes.toString("base64")}`;
}

export const fal: ImageAdapter = async (request, service, context) => {
  const { aspectRatio, resolution, quality, background } = request;
  const body: Record<string, unknown> = { prompt: request.prompt, num_images: request.count };
  if (aspectRatio) body.aspect_ratio = aspectRatio;
  if (resolution) body.resolution = resolution;
  if (quality) body.quality = quality;
  if (background) body.background = background;
  if (aspectRatio || resolution) body.image_size = frameSize(aspectRatio, resolution);
  if (request.images.length) {
    const images = request.images.map(dataUri);
    body.image_url = images[0];
    body.image_urls = images;
  }
  if (request.mask) body.mask_url = dataUri(whiteMask(request.mask));

  const headers = { authorization: `Key ${service.apiKey ?? ""}`, ...service.headers };
  const job = jobSchema.safeParse(
    await postJson(context, service, `${service.baseUrl}/${request.model}`, headers, {
      ...body,
      ...request.extraBody,
    }),
  );
  if (!job.success)
    throw new ImageError("invalid", `${service.name} answered in an unexpected format`);
  const { status_url, response_url, cancel_url } = job.data;
  if (![status_url, response_url, cancel_url].every((url) => sameHost(service, url)))
    throw new ImageError("invalid", `${service.name} returned a job URL on another host`);

  return cancellable(
    context,
    () => context.cancel(cancel_url, { method: "PUT", headers }),
    async () => {
      await poll(context, service, status_url, headers, (value) => {
        const parsed = statusSchema.safeParse(value);
        if (!parsed.success)
          throw new ImageError("invalid", `${service.name} answered in an unexpected format`);
        if (parsed.data.status === "COMPLETED") {
          if (parsed.data.error != null) throw failureOf(service, parsed.data);
          return true;
        }
        const stage = parsed.data.status === "IN_QUEUE" ? "queued" : "drawing";
        for (let index = 0; index < request.count; index += 1) context.report({ index, stage });
      });
      const result = resultSchema.safeParse(
        await readJson(service, await send(context, service, response_url, { headers })),
      );
      if (!result.success)
        throw new ImageError("invalid", `${service.name} answered in an unexpected format`);
      const pictures = result.data.images ?? (result.data.image ? [result.data.image] : []);
      if (!pictures.length) throw new ImageError("empty", `${service.name} returned no picture`);
      const images = await Promise.all(pictures.map(({ url }) => download(context, service, url)));
      return { images, notes: [] };
    },
  );
};
