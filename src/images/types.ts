import type {
  ImageAspectRatio,
  ImageProtocol,
  OpenAiImagesDialect,
} from "../../shared/image-generation";

export interface ImageInput {
  bytes: Buffer;
  mediaType: string;
  name: string;
}

export interface ImageRequest {
  prompt: string;
  model: string;
  count: number;
  aspectRatio?: ImageAspectRatio | undefined;
  resolution?: "1K" | "2K" | "4K" | undefined;
  quality?: "low" | "medium" | "high" | undefined;
  background?: "transparent" | "opaque" | undefined;
  images: readonly ImageInput[];
  /** Transparent pixels mark the area to change. Adapters convert other conventions. */
  mask?: ImageInput | undefined;
  extraBody?: Record<string, unknown> | undefined;
}

/** A service with its address and key already resolved. */
export interface ImageService {
  id: string;
  name: string;
  protocol: ImageProtocol;
  dialect: OpenAiImagesDialect;
  baseUrl: string;
  apiKey?: string | undefined;
  headers: Record<string, string>;
  proxy?: string | undefined;
  timeoutMs: number;
  chatModel?: string | undefined;
  workflow?: string | undefined;
}

export interface GeneratedImage {
  bytes: Buffer;
  mediaType: string;
  revisedPrompt?: string | undefined;
}

export interface ImageOutcome {
  images: GeneratedImage[];
  /** Facts the agent must know: an ignored option, a picture that failed while others arrived. */
  notes: string[];
}

export interface ImageStep {
  index: number;
  stage: "queued" | "drawing";
  progress?: number | undefined;
  preview?: Buffer | undefined;
}

export interface ImageContext {
  signal: AbortSignal;
  /** The only way out to the network: policy, proxy, timeout and redaction live behind it. */
  fetch(url: string, init?: RequestInit): Promise<Response>;
  report(step: ImageStep): void;
  /** A finished picture came in. */
  arrived(): void;
  /** Tells the service to stop a job after `signal` fired. Best effort, never throws. */
  cancel(url: string, init: RequestInit): Promise<void>;
}

export type ImageAdapter = (
  request: ImageRequest,
  service: ImageService,
  context: ImageContext,
) => Promise<ImageOutcome>;

export type ImageErrorKind =
  | "moderation"
  | "auth"
  | "quota"
  | "invalid"
  | "transient"
  | "empty"
  | "timeout";

export class ImageError extends Error {
  constructor(
    readonly kind: ImageErrorKind,
    message: string,
    options?: ErrorOptions,
  ) {
    super(message, options);
    this.name = "ImageError";
  }
}
