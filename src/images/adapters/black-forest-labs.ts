import { z } from "zod";
import { frameSize } from "../frame";
import { download, each, poll, postJson, sameHost } from "../http";
import { whiteMask } from "../mask";
import { type ImageAdapter, ImageError } from "../types";

const FLUX_3_MODELS = new Set(["flux-3.1-image", "flux-3-image"]);
const jobSchema = z.looseObject({ id: z.string(), polling_url: z.url() });
const statusSchema = z.looseObject({
  status: z.enum([
    "Pending",
    "Reasoning",
    "Generating",
    "Ready",
    "Request Moderated",
    "Content Moderated",
    "Error",
    "Task not found",
    "No Card Generated",
  ]),
  progress: z.unknown().optional(),
  result: z.looseObject({ sample: z.string().nullish() }).nullish(),
  details: z.unknown().optional(),
});
const moderationDetails = z.looseObject({ "Moderation Reasons": z.array(z.string()) });

export const blackForestLabs: ImageAdapter = async (request, service, context) => {
  if (request.images.length > 8)
    throw new ImageError("invalid", `${service.name} accepts at most eight input images`);
  if (request.mask && request.model !== "flux-3.1-image")
    throw new ImageError("invalid", `${service.name} does not accept a mask`);

  const { aspectRatio, resolution } = request;
  const inputs = request.images.map((image) => image.bytes.toString("base64"));
  const body: Record<string, unknown> = { prompt: request.prompt };
  if (FLUX_3_MODELS.has(request.model)) {
    if (inputs.length) body.images = inputs;
    if (aspectRatio) body.aspect_ratio = aspectRatio;
    if (resolution) body.resolution = resolution.toLowerCase();
    if (request.mask) body.mask = whiteMask(request.mask).bytes.toString("base64");
  } else {
    for (const [index, image] of inputs.entries())
      body[index === 0 ? "input_image" : `input_image_${index + 1}`] = image;
    if (aspectRatio || resolution) Object.assign(body, frameSize(aspectRatio, resolution));
  }

  const headers = { "x-key": service.apiKey ?? "", ...service.headers };
  const outcome = await each(context, request.count, async (index) => {
    const job = jobSchema.safeParse(
      await postJson(context, service, `${service.baseUrl}/${request.model}`, headers, {
        ...body,
        ...request.extraBody,
      }),
    );
    if (!job.success)
      throw new ImageError("invalid", `${service.name} answered in an unexpected format`);
    if (!sameHost(service, job.data.polling_url, "bfl.ai"))
      throw new ImageError("invalid", `${service.name} returned a polling URL on another host`);

    const link = await poll(context, service, job.data.polling_url, headers, (value) => {
      const parsed = statusSchema.safeParse(value);
      if (!parsed.success)
        throw new ImageError("invalid", `${service.name} answered in an unexpected format`);
      const { status, progress, result, details } = parsed.data;
      switch (status) {
        case "Pending":
          context.report({ index, stage: "queued" });
          return;
        case "Reasoning":
        case "Generating":
          context.report({
            index,
            stage: "drawing",
            progress:
              typeof progress === "number" && Number.isFinite(progress)
                ? Math.max(0, Math.min(1, progress > 1 ? progress / 100 : progress))
                : undefined,
          });
          return;
        case "Ready":
          if (!result?.sample) throw new ImageError("empty", `${service.name} returned no picture`);
          return result.sample;
        case "Request Moderated":
        case "Content Moderated": {
          const reasons = moderationDetails.safeParse(details);
          const explanation = reasons.data?.["Moderation Reasons"].join(", ");
          throw new ImageError("moderation", `${service.name}: ${explanation || status}`);
        }
        default:
          throw new ImageError("invalid", `${service.name}: ${status}`);
      }
    });
    return download(context, service, link);
  });

  if (request.quality) outcome.notes.push(`${service.name} ignored quality.`);
  if (request.background) outcome.notes.push(`${service.name} ignored background.`);
  return outcome;
};
