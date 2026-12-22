import { z } from "zod";
import { parseSse } from "../../providers/sse";
import { frameSize } from "../frame";
import { decodeImage, each, failureOf, send } from "../http";
import {
  type GeneratedImage,
  type ImageAdapter,
  type ImageContext,
  ImageError,
  type ImageInput,
  type ImageService,
} from "../types";

const eventType = z.looseObject({ type: z.string() });
const errorObject = z.looseObject({});
const partialImage = z.looseObject({ partial_image_b64: z.string() });
const outputItem = z.looseObject({ item: z.looseObject({ type: z.string() }) });
const imageItem = z.looseObject({
  status: z.string().nullish(),
  error: errorObject.nullish(),
  result: z.string().nullish(),
  revised_prompt: z.string().nullish(),
});
const failedResponse = z.looseObject({ response: z.looseObject({ error: errorObject.nullish() }) });
const streamError = z.looseObject({ error: errorObject.nullish() });

function dataUri({ mediaType, bytes }: ImageInput): string {
  return `data:${mediaType};base64,${bytes.toString("base64")}`;
}

function unexpected(service: ImageService): ImageError {
  return new ImageError("invalid", `${service.name} answered in an unexpected format`);
}

async function readStream(
  response: Response,
  context: ImageContext,
  service: ImageService,
  index: number,
): Promise<GeneratedImage> {
  if (response.body) {
    for await (const { data } of parseSse(response.body, context.signal)) {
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
        case "response.image_generation_call.in_progress":
          context.report({ index, stage: "queued" });
          break;
        case "response.image_generation_call.generating":
          context.report({ index, stage: "drawing" });
          break;
        case "response.image_generation_call.partial_image": {
          // A broken draft must not lose the finished picture that follows it.
          const partial = partialImage.safeParse(payload);
          if (partial.success)
            context.report({
              index,
              stage: "drawing",
              preview: Buffer.from(partial.data.partial_image_b64, "base64"),
            });
          break;
        }
        case "response.output_item.done": {
          const output = outputItem.safeParse(payload);
          if (!output.success) throw unexpected(service);
          if (output.data.item.type !== "image_generation_call") break;
          const parsed = imageItem.safeParse(output.data.item);
          if (!parsed.success) throw unexpected(service);
          const item = parsed.data;
          if (item.status === "failed" || item.error)
            throw failureOf(service, { error: item.error });
          if (item.result) {
            const image = decodeImage(item.result);
            if (item.revised_prompt != null) image.revisedPrompt = item.revised_prompt;
            return image;
          }
          break;
        }
        case "response.failed": {
          const failed = failedResponse.safeParse(payload);
          if (!failed.success) throw unexpected(service);
          throw failureOf(service, failed.data.response);
        }
        case "error": {
          const error = streamError.safeParse(payload);
          if (!error.success) throw unexpected(service);
          throw failureOf(service, error.data);
        }
      }
    }
  }
  throw new ImageError("empty", `${service.name} returned no picture`);
}

export const openAiResponses: ImageAdapter = async (request, service, context) => {
  if (!service.chatModel) {
    throw new ImageError("invalid", `Set the chat model for ${service.name} in Settings`);
  }
  const { prompt, model, aspectRatio, resolution, quality, background, mask } = request;
  const tool: Record<string, unknown> = { type: "image_generation", model, partial_images: 2 };
  if (aspectRatio || resolution) {
    const { width, height } = frameSize(aspectRatio, resolution);
    tool.size = `${width}x${height}`;
  }
  if (quality) tool.quality = quality;
  if (background) tool.background = background;
  if (mask) tool.input_image_mask = { image_url: dataUri(mask) };

  const body = JSON.stringify({
    model: service.chatModel,
    stream: true,
    tool_choice: { type: "image_generation" },
    input: [
      {
        role: "user",
        content: [
          { type: "input_text", text: prompt },
          ...request.images.map((image) => ({ type: "input_image", image_url: dataUri(image) })),
        ],
      },
    ],
    tools: [{ ...tool, ...request.extraBody }],
  });
  const headers = {
    "content-type": "application/json",
    ...(service.apiKey ? { authorization: `Bearer ${service.apiKey}` } : {}),
    ...Object.fromEntries(new Headers(service.headers)),
  };
  return each(context, request.count, async (index) => {
    const response = await send(context, service, `${service.baseUrl}/responses`, {
      method: "POST",
      headers,
      body,
    });
    return readStream(response, context, service, index);
  });
};
