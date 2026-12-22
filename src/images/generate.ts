import type { ImageProtocol } from "../../shared/image-generation";
import { automatic1111 } from "./adapters/automatic1111";
import { blackForestLabs } from "./adapters/black-forest-labs";
import { comfyui } from "./adapters/comfyui";
import { dashscope } from "./adapters/dashscope";
import { fal } from "./adapters/fal";
import { gemini } from "./adapters/gemini";
import { ideogram } from "./adapters/ideogram";
import { openAiChat } from "./adapters/openai-chat";
import { openAiImages } from "./adapters/openai-images";
import { openAiResponses } from "./adapters/openai-responses";
import { replicate } from "./adapters/replicate";
import { stability } from "./adapters/stability";
import { createImageContext, type ImageContextOptions } from "./http";
import type { ImageAdapter, ImageOutcome, ImageRequest, ImageService, ImageStep } from "./types";
import { ImageError } from "./types";

const ADAPTERS: Record<ImageProtocol, ImageAdapter> = {
  "openai-images": openAiImages,
  "openai-responses": openAiResponses,
  "openai-chat": openAiChat,
  gemini,
  "black-forest-labs": blackForestLabs,
  fal,
  replicate,
  ideogram,
  dashscope,
  stability,
  comfyui,
  automatic1111,
};

/** Runs one request on the service's own API until it stops making progress. */
export async function generateImages(
  request: ImageRequest,
  service: ImageService,
  options: Omit<ImageContextOptions, "proxy" | "arrived">,
): Promise<ImageOutcome> {
  const idle = new AbortController();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const progressed = () => {
    clearTimeout(timer);
    timer = setTimeout(() => idle.abort(), service.timeoutMs);
  };
  const seen = new Map<number, ImageStep>();
  const context = createImageContext({
    ...options,
    proxy: service.proxy,
    signal: AbortSignal.any([options.signal, idle.signal]),
    arrived: progressed,
    report(step) {
      const last = seen.get(step.index);
      const preview = step.preview ?? last?.preview;
      // A service repeating the same status, or the same draft, is not moving.
      if (
        last?.stage !== step.stage ||
        last.progress !== step.progress ||
        (step.preview && !last.preview?.equals(step.preview))
      )
        progressed();
      seen.set(step.index, { ...step, preview });
      options.report(step);
    },
  });
  progressed();
  try {
    return await ADAPTERS[service.protocol](request, service, context);
  } catch (error) {
    if (idle.signal.aborted && !options.signal.aborted)
      throw new ImageError(
        "timeout",
        `${service.name} made no progress for ${Math.round(service.timeoutMs / 1000)} seconds`,
        { cause: error },
      );
    throw error;
  } finally {
    clearTimeout(timer);
  }
}
