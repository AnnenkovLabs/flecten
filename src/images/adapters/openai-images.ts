import { z } from "zod";
import { parseSse } from "../../providers/sse";
import { frameSize } from "../frame";
import { decodeImage, download, each, failureOf, readJson, send, serviceError } from "../http";
import {
  type GeneratedImage,
  type ImageAdapter,
  type ImageContext,
  ImageError,
  type ImageInput,
  type ImageRequest,
  type ImageService,
} from "../types";

const picture = z.looseObject({
  b64_json: z.string().nullish(),
  url: z.string().nullish(),
  revised_prompt: z.string().nullish(),
});
const answer = z.looseObject({
  data: z.array(
    picture.extend({
      respect_moderation: z.boolean().nullish(),
      error: z.looseObject({}).nullish(),
    }),
  ),
});
const eventType = z.looseObject({ type: z.string() });
const partialImage = z.looseObject({ b64_json: z.string() });
const streamError = z.looseObject({ error: z.looseObject({}) });

function requestFields(
  request: ImageRequest,
  service: ImageService,
  batch: boolean,
  notes: string[],
) {
  const { dialect } = service;
  const { model, prompt, count, aspectRatio, resolution, quality, background } = request;
  const fields: Record<string, unknown> = { model, prompt };
  if (batch && count > 1) fields.n = count;
  if (dialect.frame === "size" && (aspectRatio || resolution)) {
    const { width, height } = frameSize(aspectRatio, resolution, dialect.defaultResolution);
    fields.size = `${width}x${height}`;
  }
  if (dialect.frame === "aspect") {
    if (aspectRatio) fields.aspect_ratio = aspectRatio;
    if (resolution) {
      fields[dialect.resolutionField ?? "resolution"] =
        service.id === "xai" ? resolution.toLowerCase() : resolution;
    }
  }
  if (quality) {
    if (dialect.supports.includes("quality")) fields.quality = quality;
    else notes.push(`${service.name} ignored quality.`);
  }
  if (background) {
    if (dialect.supports.includes("background")) {
      fields.background = background;
      if (background === "transparent") fields.output_format = "png";
    } else notes.push(`${service.name} ignored background.`);
  }
  if (dialect.askBase64) fields.response_format = "b64_json";
  if (dialect.stream) fields.stream = true;
  if (dialect.drafts) fields.partial_images = dialect.drafts;
  return fields;
}

function inputFields(request: ImageRequest, service: ImageService): Record<string, unknown> {
  if (request.images.length === 0 || service.dialect.inputs === "multipart") return {};
  const urls = request.images.map(
    ({ mediaType, bytes }) => `data:${mediaType};base64,${bytes.toString("base64")}`,
  );
  switch (service.dialect.inputs) {
    case "json": {
      const images = urls.map((url) => ({ url, type: "image_url" }));
      return images.length === 1 ? { image: images[0] } : { images };
    }
    case "input_references":
      return { input_references: urls.map((url) => ({ type: "image_url", image_url: { url } })) };
    case "image":
      return { image: urls.length === 1 ? urls[0] : urls };
  }
}

function appendImage(form: FormData, field: string, image: ImageInput) {
  form.append(
    field,
    new Blob([Uint8Array.from(image.bytes)], { type: image.mediaType }),
    image.name,
  );
}

function appendField(form: FormData, field: string, value: unknown) {
  form.append(field, typeof value === "object" ? JSON.stringify(value) : String(value));
}

function editForm(fields: Record<string, unknown>, request: ImageRequest): FormData {
  const form = new FormData();
  for (const [field, value] of Object.entries(fields)) appendField(form, field, value);
  const field = request.images.length === 1 ? "image" : "image[]";
  for (const image of request.images) appendImage(form, field, image);
  if (request.mask) appendImage(form, "mask", request.mask);
  for (const [name, value] of Object.entries(request.extraBody ?? {})) {
    form.delete(name);
    appendField(form, name, value);
  }
  return form;
}

function unexpected(service: ImageService): ImageError {
  return new ImageError("invalid", `${service.name} answered in an unexpected format`);
}

async function readPicture(
  context: ImageContext,
  service: ImageService,
  item: z.infer<typeof picture>,
): Promise<GeneratedImage | undefined> {
  const image = item.b64_json
    ? decodeImage(item.b64_json)
    : item.url
      ? await download(context, service, item.url)
      : undefined;
  if (image && item.revised_prompt != null) image.revisedPrompt = item.revised_prompt;
  return image;
}

async function readImages(
  response: Response,
  service: ImageService,
  context: ImageContext,
  notes: string[],
): Promise<[GeneratedImage, ...GeneratedImage[]]> {
  const parsed = answer.safeParse(await readJson(service, response));
  if (!parsed.success) throw unexpected(service);

  const images: GeneratedImage[] = [];
  const refusals = [];
  for (const item of parsed.data.data) {
    if (item.respect_moderation === false || item.error) {
      refusals.push(item);
      continue;
    }
    const image = await readPicture(context, service, item);
    if (image) images.push(image);
  }
  const [first, ...rest] = images;
  const [refusal] = refusals;
  if (!first && refusal) {
    const { message, code } = serviceError(refusal);
    throw new ImageError(
      "moderation",
      message ?? code ?? `One picture was refused by ${service.name}.`,
    );
  }
  if (!first) throw new ImageError("empty", `${service.name} returned no picture`);
  notes.push(...refusals.map(() => `One picture was refused by ${service.name}.`));
  return [first, ...rest];
}

async function readStream(
  body: ReadableStream<Uint8Array>,
  service: ImageService,
  context: ImageContext,
  index: number,
): Promise<GeneratedImage> {
  for await (const { data } of parseSse(body, context.signal)) {
    if (data === "[DONE]") continue;
    let payload: unknown;
    try {
      payload = JSON.parse(data);
    } catch {
      throw unexpected(service);
    }
    const event = eventType.safeParse(payload);
    if (!event.success) throw unexpected(service);

    switch (event.data.type) {
      case "image_generation.partial_image":
      case "image_edit.partial_image": {
        // A broken draft must not lose the finished picture that follows it.
        const partial = partialImage.safeParse(payload);
        if (partial.success)
          context.report({
            index,
            stage: "drawing",
            preview: Buffer.from(partial.data.b64_json, "base64"),
          });
        break;
      }
      case "image_generation.completed":
      case "image_edit.completed": {
        const completed = picture.safeParse(payload);
        if (!completed.success) throw unexpected(service);
        const image = await readPicture(context, service, completed.data);
        if (image) return image;
        break;
      }
      case "error": {
        const error = streamError.safeParse(payload);
        if (!error.success) throw unexpected(service);
        throw failureOf(service, error.data);
      }
    }
  }
  throw new ImageError("empty", `${service.name} returned no picture`);
}

export const openAiImages: ImageAdapter = async (request, service, context) => {
  const { dialect, baseUrl, apiKey } = service;
  if (request.mask) {
    if (!dialect.supports.includes("mask") || dialect.inputs !== "multipart") {
      throw new ImageError("invalid", `${service.name} does not accept a mask`);
    }
    if (request.images.length === 0) {
      throw new ImageError("invalid", `${service.name} requires input images with a mask`);
    }
  }

  const hasImages = request.images.length > 0;
  const multipart = hasImages && dialect.inputs === "multipart";
  const editing = multipart || (hasImages && dialect.inputs === "json");
  const operation = editing ? "edits" : "generations";
  const url = dialect.azure
    ? `${baseUrl}/openai/deployments/${encodeURIComponent(request.model)}/images/${operation}?api-version=2025-04-01-preview`
    : `${baseUrl}${editing ? "/images/edits" : (dialect.path ?? "/images/generations")}`;
  const keyHeader = dialect.azure ? "api-key" : "authorization";
  const headers = {
    ...(multipart ? {} : { "content-type": "application/json" }),
    ...(apiKey ? { [keyHeader]: dialect.azure ? apiKey : `Bearer ${apiKey}` } : {}),
    ...Object.fromEntries(new Headers(service.headers)),
  };

  const notes: string[] = [];
  const batch = !dialect.stream && dialect.batch !== false;
  const fields = {
    ...requestFields(request, service, batch, notes),
    ...inputFields(request, service),
    ...dialect.body,
  };
  const create = () =>
    send(context, service, url, {
      method: "POST",
      headers,
      body: multipart
        ? editForm(fields, request)
        : JSON.stringify({ ...fields, ...request.extraBody }),
    });

  if (batch) return { images: await readImages(await create(), service, context, notes), notes };

  const outcome = await each(context, request.count, async (index) => {
    const response = await create();
    const mediaType = response.headers.get("content-type")?.split(";")[0]?.trim().toLowerCase();
    if (dialect.stream && mediaType === "text/event-stream") {
      if (!response.body) throw new ImageError("empty", `${service.name} returned no picture`);
      return readStream(response.body, service, context, index);
    }
    const [image] = await readImages(response, service, context, notes);
    return image;
  });
  return { images: outcome.images, notes: [...notes, ...outcome.notes] };
};
