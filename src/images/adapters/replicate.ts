import { z } from "zod";
import { frameSize } from "../frame";
import { cancellable, download, each, poll, postJson, readJson, sameHost, send } from "../http";
import { whiteMask } from "../mask";
import { type ImageAdapter, ImageError, type ImageInput, type ImageStep } from "../types";

const inputFieldsSchema = z.record(z.string(), z.looseObject({ type: z.string().optional() }));
const modelSchema = z.looseObject({
  latest_version: z
    .looseObject({
      openapi_schema: z
        .looseObject({
          components: z
            .looseObject({
              schemas: z
                .looseObject({
                  Input: z.looseObject({ properties: inputFieldsSchema.optional() }).optional(),
                })
                .optional(),
            })
            .optional(),
        })
        .nullish(),
    })
    .nullish(),
});
const statusSchema = z.looseObject({
  status: z.enum(["starting", "processing", "succeeded", "failed", "canceled", "aborted"]),
  output: z.union([z.string(), z.array(z.string())]).nullish(),
  error: z.string().nullish(),
});
const jobSchema = statusSchema.extend({
  id: z.string(),
  urls: z.looseObject({ get: z.url(), cancel: z.url() }),
});
const pictureFields = [
  "image_input",
  "input_images",
  "images",
  "reference_images",
  "input_image",
  "image",
  "image_prompt",
];

function dataUri(image: ImageInput): string {
  return `data:${image.mediaType};base64,${image.bytes.toString("base64")}`;
}

export const replicate: ImageAdapter = async (request, service, context) => {
  const versionStart = request.model.indexOf(":");
  const model = versionStart === -1 ? request.model : request.model.slice(0, versionStart);
  const version = versionStart === -1 ? undefined : request.model.slice(versionStart + 1);
  const modelUrl = `${service.baseUrl}/models/${model}`;
  const headers = { authorization: `Bearer ${service.apiKey ?? ""}`, ...service.headers };
  const modelInfo = modelSchema.safeParse(
    await readJson(service, await send(context, service, modelUrl, { headers })),
  );
  if (!modelInfo.success)
    throw new ImageError("invalid", `${service.name} answered in an unexpected format`);

  const fields =
    modelInfo.data.latest_version?.openapi_schema?.components?.schemas?.Input?.properties ?? {};
  const hasField = (name: string) => Object.hasOwn(fields, name);
  const input: Record<string, unknown> = { prompt: request.prompt };
  const notes: string[] = [];
  const { aspectRatio, resolution } = request;
  if (aspectRatio && hasField("aspect_ratio")) input.aspect_ratio = aspectRatio;
  else if ((aspectRatio || resolution) && hasField("width") && hasField("height"))
    Object.assign(input, frameSize(aspectRatio, resolution));
  else if (aspectRatio) notes.push(`${service.name} ignored aspectRatio.`);

  for (const key of ["resolution", "quality", "background"] as const) {
    if (!request[key]) continue;
    if (hasField(key)) input[key] = request[key];
    else notes.push(`${service.name} ignored ${key}.`);
  }

  if (request.images.length) {
    const field = pictureFields.find(hasField);
    if (!field) throw new ImageError("invalid", `${service.name} does not accept input images`);
    const pictures = request.images.map(dataUri);
    if (fields[field]?.type === "array") input[field] = pictures;
    else {
      if (pictures.length > 1)
        throw new ImageError("invalid", `${service.name} accepts one input image`);
      input[field] = pictures[0];
    }
  }
  if (request.mask) {
    if (!hasField("mask"))
      throw new ImageError("invalid", `${service.name} does not accept a mask`);
    input.mask = dataUri(whiteMask(request.mask));
  }

  const countField = ["num_outputs", "number_of_images"].find(hasField);
  if (countField) input[countField] = request.count;
  const url = version === undefined ? `${modelUrl}/predictions` : `${service.baseUrl}/predictions`;
  const body = {
    ...(version === undefined ? {} : { version }),
    input: { ...input, ...request.extraBody },
  };

  async function run(index: number, count: number): Promise<string[]> {
    const job = jobSchema.safeParse(await postJson(context, service, url, headers, body));
    if (!job.success)
      throw new ImageError("invalid", `${service.name} answered in an unexpected format`);
    const { get, cancel } = job.data.urls;
    if (!sameHost(service, get) || !sameHost(service, cancel))
      throw new ImageError("invalid", `${service.name} returned a job URL on another host`);

    function report(stage: ImageStep["stage"]): void {
      for (let offset = 0; offset < count; offset += 1)
        context.report({ index: index + offset, stage });
    }

    function read({ status, output, error }: z.infer<typeof statusSchema>): string[] | undefined {
      switch (status) {
        case "starting":
          report("queued");
          return;
        case "processing":
          report("drawing");
          return;
        case "succeeded":
          if (!output?.length) throw new ImageError("empty", `${service.name} returned no picture`);
          return typeof output === "string" ? [output] : output;
        case "failed":
          throw new ImageError("invalid", `${service.name}: ${error || status}`);
        default:
          throw new ImageError("invalid", `${service.name} was canceled`);
      }
    }

    return cancellable(
      context,
      () => context.cancel(cancel, { method: "POST", headers }),
      async () =>
        read(job.data) ??
        poll(context, service, get, headers, (value) => {
          const parsed = statusSchema.safeParse(value);
          if (!parsed.success)
            throw new ImageError("invalid", `${service.name} answered in an unexpected format`);
          return read(parsed.data);
        }),
    );
  }

  if (countField) {
    const links = await run(0, request.count);
    const images = await Promise.all(links.map((link) => download(context, service, link)));
    return { images, notes };
  }
  const outcome = await each(context, request.count, async (index) => {
    const [link] = await run(index, 1);
    if (!link) throw new ImageError("empty", `${service.name} returned no picture`);
    return download(context, service, link);
  });
  return { images: outcome.images, notes: [...notes, ...outcome.notes] };
};
