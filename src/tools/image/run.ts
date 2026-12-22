import type {
  GeneratedImagesData,
  ImageModelConfig,
  SavedImage,
} from "../../../shared/image-generation";
import type { HarnessConfig } from "../../config/schema";
import { type AttachmentReference, MAX_ATTACHMENT_BYTES } from "../../core/attachment-reference";
import { imageDimensions } from "../../core/media";
import type { ToolResult } from "../../core/types";
import { generateImages } from "../../images/generate";
import { networkProblem } from "../../images/http";
import { resolveImageService } from "../../images/service";
import {
  type GeneratedImage,
  ImageError,
  type ImageErrorKind,
  type ImageOutcome,
  type ImageStep,
} from "../../images/types";
import { resizeEncodedImage } from "../../providers/image-codec";
import { redactKnown } from "../../util/redact";
import { defineTool, type Tool, type ToolContext } from "../types";
import { displayPath } from "../util/paths";
import { outputPath, readInput, saveImage } from "./files";
import { type GenerateImageArgs, generateImageSpec } from "./schema";

const PREVIEW_EDGE = 768;
const PREVIEW_BYTES = 300_000;
const COPY_EDGE = 2048;
/** The service's time limit counts only time without progress; this ends a job that never ends. */
const JOB_CEILING_MS = 6 * 60 * 60_000;

const ADVICE: Record<ImageErrorKind, string> = {
  moderation:
    "The service refused this content. Do not send the same prompt again. Tell the user what was refused, or change the part that caused it.",
  auth: "The user has to fix this in Settings, Models, Images. Do not retry.",
  quota: "The service is out of quota or limits requests. Do not retry right away.",
  invalid: "Change the request before trying again.",
  transient: "One more try is reasonable. The service may have charged for this one.",
  empty: "The service may have charged for this. Change the prompt before trying again.",
  timeout: "The service may have charged for this. Ask the user before trying again.",
};

/** The image tool for the models in Settings, or nothing when there are none. */
export function generateImageTool(
  config: Pick<HarnessConfig, "images" | "providers">,
): Tool | undefined {
  const [first, ...rest] = config.images?.models ?? [];
  if (!first) return undefined;
  const models = [first, ...rest] as const;
  const modelOf = (args: GenerateImageArgs) =>
    models.find((model) => model.id === args.model) ?? first;
  return defineTool<GenerateImageArgs>({
    ...generateImageSpec([first, ...rest]),
    mutating: true,
    timeoutMs: () => JOB_CEILING_MS,
    execute: (args, context) => run(args, modelOf(args), models, config, context),
  });
}

async function run(
  args: GenerateImageArgs,
  model: ImageModelConfig,
  models: readonly ImageModelConfig[],
  config: Pick<HarnessConfig, "images" | "providers">,
  context: ToolContext,
): Promise<ToolResult> {
  const requested = args.count ?? 1;
  let outcome: ImageOutcome;
  let target: string;
  try {
    if (args.mask && !args.images?.length)
      throw new ImageError(
        "invalid",
        "A mask marks an area of a picture: pass that picture in images.",
      );
    const service = resolveImageService(config, model.service);
    // Every local problem comes up before the paid request.
    target = await outputPath(args, context);
    const images = await Promise.all((args.images ?? []).map((path) => readInput(path, context)));
    const mask = args.mask ? await readInput(args.mask, context) : undefined;
    outcome = await generateImages(
      {
        prompt: args.prompt,
        model: model.model,
        count: requested,
        aspectRatio: args.aspectRatio,
        resolution: args.resolution,
        quality: args.quality,
        background: args.background,
        images,
        mask,
        extraBody: model.extraBody,
      },
      service,
      {
        signal: context.signal,
        networkProblem: (url) => networkProblem(url, context.sandbox),
        report: (step) => report(step, context),
      },
    );
  } catch (error) {
    return failure(error, model, models, context);
  }

  const saved: SavedImage[] = [];
  const attachments: AttachmentReference[] = [];
  const problems = [...outcome.notes];
  for (const image of outcome.images) {
    try {
      const path = displayPath(context.cwd, await saveImage(target, image));
      const size = imageDimensions(image.bytes, image.mediaType);
      const entry: SavedImage = {
        path,
        mediaType: image.mediaType,
        bytes: image.bytes.length,
        ...(size ? { width: size[0], height: size[1] } : {}),
      };
      const reference = await keep(image, path, context);
      if (reference) {
        entry.attachmentId = reference.id;
        attachments.push(reference);
      }
      saved.push(entry);
    } catch (error) {
      problems.push(
        `A finished picture could not be saved: ${error instanceof Error ? error.message : String(error)}`,
      );
    }
  }
  if (saved.length === 0) return { ok: false, output: "", error: problems.join("\n") };

  const revisedPrompt = outcome.images.find((image) => image.revisedPrompt)?.revisedPrompt;
  const data: GeneratedImagesData = {
    kind: "generated_images",
    model: model.id,
    prompt: args.prompt,
    requested,
    images: saved,
    ...(revisedPrompt ? { revisedPrompt } : {}),
  };
  const lines = saved.map(
    (image) =>
      `- ${image.path}${image.width && image.height ? ` (${image.width}x${image.height})` : ""}`,
  );
  const output = [
    `Saved with \`${model.id}\`. The user already sees the result.`,
    lines.join("\n"),
    revisedPrompt ? `The service rewrote the prompt: ${revisedPrompt}` : "",
    problems.join("\n"),
  ]
    .filter(Boolean)
    .join("\n\n");
  return {
    ok: true,
    output,
    data,
    // A model that cannot see gets the paths and may ask `read` to describe a picture.
    ...(attachments.length > 0 && !context.inspectImage ? { attachments } : {}),
  };
}

/** Keeps a copy with the chat, so the picture stays visible after the file moves or goes away. */
async function keep(
  image: GeneratedImage,
  path: string,
  context: ToolContext,
): Promise<AttachmentReference | undefined> {
  const copy = image.bytes.length <= MAX_ATTACHMENT_BYTES ? image : shrink(image, COPY_EDGE);
  if (!copy || !context.saveMedia) return undefined;
  try {
    const [reference] = await context.saveMedia([
      { mediaType: copy.mediaType, data: copy.bytes.toString("base64"), name: path.slice(-255) },
    ]);
    return reference;
  } catch {
    // The file on disk is the result. The interface reads it by path when there is no copy.
    return undefined;
  }
}

function shrink(
  image: { bytes: Buffer; mediaType: string },
  edge: number,
  maxBytes = MAX_ATTACHMENT_BYTES,
): { bytes: Buffer; mediaType: "image/png" | "image/jpeg" } | undefined {
  const { bytes, mediaType } = image;
  if (mediaType !== "image/png" && mediaType !== "image/jpeg") return undefined;
  const size = imageDimensions(bytes, mediaType);
  if (!size) return undefined;
  const scale = Math.min(1, edge / Math.max(...size));
  if (scale === 1 && bytes.length <= maxBytes) return { bytes, mediaType };
  return resizeEncodedImage(
    bytes,
    mediaType,
    Math.max(1, Math.round(size[0] * scale)),
    Math.max(1, Math.round(size[1] * scale)),
    maxBytes,
  );
}

function report(step: ImageStep, context: ToolContext): void {
  context.reportProgress?.();
  const png = step.preview?.[0] === 137;
  const preview = step.preview
    ? shrink(
        { bytes: step.preview, mediaType: png ? "image/png" : "image/jpeg" },
        PREVIEW_EDGE,
        PREVIEW_BYTES,
      )
    : undefined;
  context.reportImage?.({
    index: step.index,
    stage: step.stage,
    ...(step.progress === undefined ? {} : { progress: Math.min(1, Math.max(0, step.progress)) }),
    ...(preview
      ? { preview: { mediaType: preview.mediaType, data: preview.bytes.toString("base64") } }
      : {}),
  });
}

function failure(
  error: unknown,
  model: ImageModelConfig,
  models: readonly ImageModelConfig[],
  context: ToolContext,
): ToolResult {
  if (context.signal.aborted) throw error;
  const message = redactKnown(
    error instanceof Error ? error.message : String(error),
    context.secrets ?? [],
  );
  if (!(error instanceof ImageError)) return { ok: false, output: "", error: message };
  const others = models.filter((other) => other.id !== model.id).map((other) => `\`${other.id}\``);
  const alternative =
    error.kind !== "moderation" && others.length > 0
      ? ` Other configured models: ${others.join(", ")}.`
      : "";
  return {
    ok: false,
    output: "",
    error: `${message}\n\n${ADVICE[error.kind]}${alternative}`,
    data: { kind: "image_error", reason: error.kind, model: model.id, message },
  };
}
