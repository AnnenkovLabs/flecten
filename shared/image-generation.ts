import { z } from "zod";

/** Live state of one picture while its tool call runs. Travels with `tool.output`, never on disk. */
export const ImageProgressSchema = z.object({
  /** Position of the picture inside the call. */
  index: z.number().int().nonnegative(),
  stage: z.enum(["queued", "drawing"]),
  /** Share of the work the service reports. Absent when it reports none. */
  progress: z.number().min(0).max(1).optional(),
  /** Unfinished picture sent by the service, downscaled for the interface. */
  preview: z
    .object({ mediaType: z.enum(["image/png", "image/jpeg"]), data: z.string().min(1) })
    .optional(),
});
export type ImageProgress = z.infer<typeof ImageProgressSchema>;

export type ToolOutputEvent = {
  type: "tool.output";
  sessionId: string;
  callId: string;
  text: string;
  image?: ImageProgress;
};

export const IMAGE_PROTOCOLS = [
  "openai-images",
  "openai-responses",
  "openai-chat",
  "gemini",
  "black-forest-labs",
  "fal",
  "replicate",
  "ideogram",
  "dashscope",
  "stability",
  "comfyui",
  "automatic1111",
] as const;
export const ImageProtocolSchema = z.enum(IMAGE_PROTOCOLS);
export type ImageProtocol = z.infer<typeof ImageProtocolSchema>;

/**
 * How a service departs from the OpenAI Images API: where input pictures go and how the
 * frame is described. `size` is WIDTHxHEIGHT, `aspect` is a ratio plus a resolution class.
 */
export interface OpenAiImagesDialect {
  /** `multipart` and `json` post to /edits, the other two add a field to /generations. */
  inputs: "multipart" | "json" | "input_references" | "image";
  frame: "size" | "aspect";
  /** Services that answer with links unless asked for base64. */
  askBase64: boolean;
  /** Answers over SSE. One request then makes one picture. */
  stream?: boolean;
  /** How many unfinished pictures to ask for along the way, where the service has that field. */
  drafts?: number;
  /** False when `n` is not understood and every picture needs its own request. */
  batch?: boolean;
  /** Request fields beyond the common ones that the service understands. */
  supports: readonly ("quality" | "background" | "mask")[];
  /** Name of the resolution field in `aspect` frames. */
  resolutionField?: string;
  /** Picture size when only a shape was asked for. */
  defaultResolution?: "1K" | "2K";
  /** Always sent. */
  body?: Record<string, unknown>;
  modelsPath?: string;
  /** Azure puts the deployment into the path and the key into `api-key`. */
  azure?: boolean;
  path?: string;
}

export interface ImageServiceMeta {
  id: string;
  name: string;
  protocol: ImageProtocol;
  baseUrl: string;
  apiKeyEnv?: string;
  key: "required" | "optional" | "none";
  dialect?: OpenAiImagesDialect;
  models: readonly string[];
}

const OPENAI_DIALECT: OpenAiImagesDialect = {
  inputs: "multipart",
  frame: "size",
  askBase64: false,
  supports: ["quality", "background", "mask"],
};

export const IMAGE_SERVICES: readonly ImageServiceMeta[] = [
  {
    id: "openai",
    name: "OpenAI",
    protocol: "openai-images",
    baseUrl: "https://api.openai.com/v1",
    apiKeyEnv: "OPENAI_API_KEY",
    key: "required",
    dialect: { ...OPENAI_DIALECT, stream: true, drafts: 2 },
    models: ["gpt-image-2.6-sunburst", "gpt-image-2.6-flare"],
  },
  {
    id: "google",
    name: "Google Gemini",
    protocol: "gemini",
    baseUrl: "https://generativelanguage.googleapis.com/v1beta",
    apiKeyEnv: "GEMINI_API_KEY",
    key: "required",
    models: [
      "gemini-nano-banana-3",
      "gemini-nano-banana-2.1",
      "gemini-3.1-flash-image",
      "gemini-3-pro-image",
    ],
  },
  {
    id: "openrouter",
    name: "OpenRouter",
    protocol: "openai-images",
    baseUrl: "https://openrouter.ai/api/v1",
    apiKeyEnv: "OPENROUTER_API_KEY",
    key: "required",
    dialect: {
      inputs: "input_references",
      frame: "aspect",
      askBase64: true,
      stream: true,
      supports: ["quality", "background"],
      path: "/images",
      modelsPath: "/images/models",
    },
    models: [],
  },
  {
    id: "black-forest-labs",
    name: "Black Forest Labs",
    protocol: "black-forest-labs",
    baseUrl: "https://api.bfl.ai/v1",
    apiKeyEnv: "BFL_API_KEY",
    key: "required",
    models: ["flux-3.1-image", "flux-3-image", "flux-2-pro", "flux-2-max", "flux-2-flex"],
  },
  {
    id: "xai",
    name: "xAI",
    protocol: "openai-images",
    baseUrl: "https://api.x.ai/v1",
    apiKeyEnv: "XAI_API_KEY",
    key: "required",
    dialect: { inputs: "json", frame: "aspect", askBase64: true, supports: ["quality"] },
    models: ["grok-imagine-image-2.0"],
  },
  {
    id: "seedream",
    name: "ByteDance Seedream",
    protocol: "openai-images",
    baseUrl: "https://ark.ap-southeast.bytepluses.com/api/v3",
    apiKeyEnv: "ARK_API_KEY",
    key: "required",
    dialect: {
      inputs: "image",
      frame: "size",
      askBase64: true,
      batch: false,
      supports: [],
      defaultResolution: "2K",
      body: { watermark: false },
    },
    models: ["dola-seedream-5-0-pro-260628", "seedream-5-0-260128", "seedream-4-5-251128"],
  },
  {
    id: "fal",
    name: "fal",
    protocol: "fal",
    baseUrl: "https://queue.fal.run",
    apiKeyEnv: "FAL_KEY",
    key: "required",
    models: [],
  },
  {
    id: "replicate",
    name: "Replicate",
    protocol: "replicate",
    baseUrl: "https://api.replicate.com/v1",
    apiKeyEnv: "REPLICATE_API_TOKEN",
    key: "required",
    models: [],
  },
  {
    id: "ideogram",
    name: "Ideogram",
    protocol: "ideogram",
    baseUrl: "https://api.ideogram.ai/v2",
    apiKeyEnv: "IDEOGRAM_API_KEY",
    key: "required",
    models: ["ideogram-4-6"],
  },
  {
    id: "recraft",
    name: "Recraft",
    protocol: "openai-images",
    baseUrl: "https://external.api.recraft.ai/v1",
    apiKeyEnv: "RECRAFT_API_TOKEN",
    key: "required",
    dialect: { inputs: "multipart", frame: "size", askBase64: true, supports: [] },
    models: [],
  },
  {
    id: "dashscope",
    name: "Alibaba Qwen Image",
    protocol: "dashscope",
    baseUrl: "",
    apiKeyEnv: "DASHSCOPE_API_KEY",
    key: "required",
    models: ["qwen-image-2.0-pro"],
  },
  {
    id: "minimax",
    name: "MiniMax",
    protocol: "openai-images",
    baseUrl: "https://api.minimax.io/v1",
    apiKeyEnv: "MINIMAX_API_KEY",
    key: "required",
    dialect: {
      inputs: "multipart",
      frame: "aspect",
      askBase64: false,
      supports: [],
      resolutionField: "area",
    },
    models: ["MiniMax-H3-Image"],
  },
  {
    id: "stability",
    name: "Stability AI",
    protocol: "stability",
    baseUrl: "https://api.stability.ai/v2beta",
    apiKeyEnv: "STABILITY_API_KEY",
    key: "required",
    models: ["ultra", "core", "sd3"],
  },
  {
    id: "azure",
    name: "Azure OpenAI",
    protocol: "openai-images",
    baseUrl: "",
    apiKeyEnv: "AZURE_OPENAI_API_KEY",
    key: "required",
    dialect: { ...OPENAI_DIALECT, azure: true },
    models: [],
  },
  {
    id: "comfyui",
    name: "ComfyUI",
    protocol: "comfyui",
    baseUrl: "http://127.0.0.1:8188",
    key: "none",
    models: [],
  },
  {
    id: "automatic1111",
    name: "AUTOMATIC1111",
    protocol: "automatic1111",
    baseUrl: "http://127.0.0.1:7860",
    key: "optional",
    models: [],
  },
];

const slug = z.string().regex(/^[a-z0-9][a-z0-9._-]{0,63}$/);

export const ImageServiceConfigSchema = z
  .object({
    /** Name and protocol are for services outside the catalog. */
    name: z.string().trim().min(1).max(80).optional(),
    protocol: ImageProtocolSchema.optional(),
    /** Takes the address and key of this chat provider instead of its own. */
    provider: z.string().min(1).optional(),
    baseUrl: z.string().min(1).optional(),
    apiKey: z.string().min(1).optional(),
    apiKeyEnv: z.string().min(1).optional(),
    proxy: z.string().min(1).optional(),
    headers: z.record(z.string(), z.string()).default({}),
    timeoutMs: z.number().int().min(10_000).max(3_600_000).optional(),
    /** Chat model that calls the image tool. Only the Responses protocol needs one. */
    chatModel: z.string().min(1).optional(),
    /** ComfyUI graph in API format, as JSON text. */
    workflow: z.string().min(2).max(1_000_000).optional(),
  })
  .strict();
export type ImageServiceConfig = z.infer<typeof ImageServiceConfigSchema>;

export const ImageModelConfigSchema = z
  .object({
    /** The name the agent uses to pick this model. */
    id: slug,
    service: slug,
    model: z.string().trim().min(1).max(300),
    /** The person's own words: when the agent should pick this model. */
    useWhen: z.string().max(2_000).default(""),
    extraBody: z.record(z.string(), z.unknown()).optional(),
  })
  .strict();
export type ImageModelConfig = z.infer<typeof ImageModelConfigSchema>;

/** The first model is the default one. Without models the agent has no image tool. */
export const ImagesConfigSchema = z
  .object({
    services: z.record(slug, ImageServiceConfigSchema).default({}),
    models: z.array(ImageModelConfigSchema).max(16).default([]),
  })
  .strict()
  .superRefine((config, context) => {
    const seen = new Set<string>();
    for (const [index, model] of config.models.entries()) {
      if (seen.has(model.id))
        context.addIssue({
          code: "custom",
          path: ["models", index, "id"],
          message: `duplicate image model name "${model.id}"`,
        });
      seen.add(model.id);
      if (!imageServiceMeta(model.service) && !config.services[model.service]?.protocol)
        context.addIssue({
          code: "custom",
          path: ["models", index, "service"],
          message: `unknown image service "${model.service}"`,
        });
    }
  });
export type ImagesConfig = z.infer<typeof ImagesConfigSchema>;

export function imageServiceMeta(id: string): ImageServiceMeta | undefined {
  return IMAGE_SERVICES.find((service) => service.id === id);
}

export function imageProtocolOf(id: string, entry?: ImageServiceConfig): ImageProtocol | undefined {
  return imageServiceMeta(id)?.protocol ?? entry?.protocol;
}

export function imageDialectOf(id: string): OpenAiImagesDialect {
  return imageServiceMeta(id)?.dialect ?? OPENAI_DIALECT;
}

/** Where the service's own key may be sent. A stored key is bound to this address. */
export function imageServiceAddress(id: string, entry?: ImageServiceConfig): string {
  let address = (entry?.baseUrl ?? imageServiceMeta(id)?.baseUrl ?? "").trim();
  while (address.endsWith("/")) address = address.slice(0, -1);
  return address;
}

export function imageSecretKey(id: string): string {
  return `images:${id}`;
}

export interface ImageServiceInfo {
  id: string;
  name: string;
  protocol: ImageProtocol;
  keySource: "env" | "stored" | "provider" | "none";
  /** Address and key are in place, so a model of this service can run. */
  ready: boolean;
}

/** Answer of `images.models`: checks the connection and lists what the service offers. */
export interface ImageModelsResult {
  ok: boolean;
  message: string;
  /** False when the service has no list to ask for, so the connection was not checked. */
  checked: boolean;
  models: Array<{ id: string; name: string }>;
}

export const IMAGE_ASPECT_RATIOS = [
  "1:1",
  "3:2",
  "2:3",
  "4:3",
  "3:4",
  "16:9",
  "9:16",
  "21:9",
] as const;
export type ImageAspectRatio = (typeof IMAGE_ASPECT_RATIOS)[number];
export const MAX_IMAGES_PER_CALL = 4;

/** One saved picture in the `data` of a finished `generate_image` call. */
export interface SavedImage {
  path: string;
  attachmentId?: string;
  mediaType: string;
  bytes: number;
  width?: number;
  height?: number;
}
export interface GeneratedImagesData {
  kind: "generated_images";
  model: string;
  prompt: string;
  revisedPrompt?: string;
  requested: number;
  images: SavedImage[];
}
