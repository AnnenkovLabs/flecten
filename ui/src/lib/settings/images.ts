import {
  IMAGE_SERVICES,
  type ImageModelConfig,
  type ImageModelsResult,
  type ImageProtocol,
  type ImageServiceConfig,
  type ImageServiceInfo,
  type ImagesConfig,
  imageServiceAddress,
  imageServiceMeta,
} from "../../../../shared/image-generation";
import { requestAgent } from "../desktop";
import { t } from "../i18n.svelte";
import type { AgentEvent, HarnessSettings, ProviderSettings } from "../types";
import { numberIssue } from "./validation";
import { isValidEnvVarName, webSearchUrlError } from "./web-search";

type Response = Extract<AgentEvent, { type: "response" }>;
type Providers = Record<string, ProviderSettings>;

export const MAX_IMAGE_MODELS = 16;

export const IMAGE_PROTOCOL_LABELS: Record<ImageProtocol, string> = {
  "openai-images": "OpenAI Images",
  "openai-responses": "OpenAI Responses",
  get "openai-chat"() {
    return t("OpenAI Chat with images");
  },
  gemini: "Google Gemini",
  "black-forest-labs": "Black Forest Labs",
  fal: "fal",
  replicate: "Replicate",
  ideogram: "Ideogram",
  dashscope: "Alibaba DashScope",
  stability: "Stability AI",
  comfyui: "ComfyUI",
  automatic1111: "AUTOMATIC1111",
};

export function ensureImages(config: HarnessSettings): ImagesConfig {
  config.images ??= { services: {}, models: [] };
  return config.images;
}

export function imageServiceLabel(id: string, entry?: ImageServiceConfig): string {
  return entry?.name || imageServiceMeta(id)?.name || id;
}

function isPlain(char: string): boolean {
  return (char >= "a" && char <= "z") || (char >= "0" && char <= "9");
}

/** A name that fits the config's id format: a-z 0-9 . _ -, starting with a letter or digit. */
function slugName(value: string, fallback: string): string {
  const chars = [...value.trim().toLowerCase()].map((char) =>
    isPlain(char) || char === "." || char === "_" ? char : "-",
  );
  while (chars.length > 0 && !isPlain(chars[0] ?? "")) chars.shift();
  chars.length = Math.min(chars.length, 64);
  while (chars.length > 0 && !isPlain(chars.at(-1) ?? "")) chars.pop();
  return chars.join("") || fallback;
}

function uniqueName(base: string, taken: readonly string[]): string {
  let name = base;
  for (let n = 2; taken.includes(name); n += 1) {
    const suffix = `-${n}`;
    name = `${base.slice(0, 64 - suffix.length)}${suffix}`;
  }
  return name;
}

export function imageModelId(model: string, models: readonly ImageModelConfig[]): string {
  const last = model.slice(model.lastIndexOf("/") + 1);
  return uniqueName(
    slugName(last, "image"),
    models.map((entry) => entry.id),
  );
}

export function newImageServiceId(name: string, services: ImagesConfig["services"]): string {
  return uniqueName(slugName(name, "custom"), [
    ...IMAGE_SERVICES.map((service) => service.id),
    ...Object.keys(services),
  ]);
}

export function moveImageModel(models: ImageModelConfig[], index: number, delta: -1 | 1): void {
  const moved = models[index];
  const other = models[index + delta];
  if (!moved || !other) return;
  models[index] = other;
  models[index + delta] = moved;
}

/** Connected services first, then the rest of the catalog. */
export function imageServiceChoices(
  images: ImagesConfig | undefined,
  info: readonly ImageServiceInfo[] | undefined,
): Array<{ id: string; name: string }> {
  const entries = images?.services ?? {};
  const ids = [
    ...new Set([...IMAGE_SERVICES.map((service) => service.id), ...Object.keys(entries)]),
  ];
  const connected = (id: string): boolean =>
    id in entries ||
    Boolean(info?.some((entry) => entry.id === id && entry.keySource === "env" && entry.ready));
  return [...ids.filter(connected), ...ids.filter((id) => !connected(id))].map((id) => ({
    id,
    name: imageServiceLabel(id, entries[id]),
  }));
}

function hostOf(url: string): string {
  return URL.canParse(url) ? new URL(url).host : "";
}

/** A chat provider whose key also works for this image service. */
export function reusableImageProvider(
  id: string,
  providers: Providers,
): { id: string; name: string } | undefined {
  const meta = imageServiceMeta(id);
  if (!meta || meta.key === "none") return undefined;
  const host = hostOf(meta.baseUrl);
  const found = Object.entries(providers).find(
    ([, provider]) =>
      (host !== "" && hostOf(provider.baseUrl) === host) ||
      (id === "google" && provider.protocol === "gemini"),
  );
  return found ? { id: found[0], name: found[1].name || found[0] } : undefined;
}

/** What a service still lacks before it can run, judged on the unsaved draft. */
export function imageServiceGap(
  id: string,
  entry: ImageServiceConfig | undefined,
  context: {
    providers: Providers;
    saved: ImageServiceConfig | undefined;
    info: ImageServiceInfo | undefined;
    cleared: boolean;
  },
): "" | "address" | "key" {
  const { providers, saved, info, cleared } = context;
  const shared = entry?.provider ? providers[entry.provider] : undefined;
  if (entry?.provider && !shared) return "key";
  if (!shared && !imageServiceAddress(id, entry)) return "address";
  // The saved answer holds only while the key would still go to the same place.
  const same =
    imageServiceAddress(id, saved) === imageServiceAddress(id, entry) &&
    saved?.provider === entry?.provider &&
    saved?.apiKeyEnv === entry?.apiKeyEnv;
  if (shared) return same && info && !info.ready ? "key" : "";
  if (entry?.apiKey || imageServiceMeta(id)?.key !== "required") return "";
  return same && info?.ready && !(cleared && info.keySource === "stored") ? "" : "key";
}

export function imageServiceIssue(entry: ImageServiceConfig): string {
  const address = webSearchUrlError(entry.baseUrl);
  if (address) return address;
  const env = entry.apiKeyEnv?.trim();
  if (env && !isValidEnvVarName(env))
    return t("Variable name: Latin letters, numbers, and underscores.");
  const seconds = entry.timeoutMs === undefined ? undefined : entry.timeoutMs / 1000;
  const timeout = numberIssue(seconds, 10, 3600, false);
  return timeout ? `${t("Wait without progress, sec")}: ${timeout}` : "";
}

export function imageIssue(config: HarnessSettings): string {
  const images = config.images;
  if (!images) return "";
  for (const [id, entry] of Object.entries(images.services)) {
    const issue = imageServiceIssue(entry);
    if (issue) return `${imageServiceLabel(id, entry)}: ${issue}`;
  }
  for (const [index, model] of images.models.entries()) {
    if (!imageServiceMeta(model.service) && !images.services[model.service]?.protocol)
      return t("Image model {0}: choose a service.", [index + 1]);
    if (!model.model.trim()) return t("Image model {0}: enter a model name.", [index + 1]);
  }
  return "";
}

const OPTIONAL_TEXT = [
  "name",
  "provider",
  "baseUrl",
  "apiKey",
  "apiKeyEnv",
  "proxy",
  "chatModel",
  "workflow",
] as const;

function cleanImageService(entry: ImageServiceConfig): void {
  for (const key of OPTIONAL_TEXT) if (entry[key]?.trim() === "") delete entry[key];
}

export function cleanImageSettings(config: HarnessSettings): void {
  const images = config.images;
  if (!images) return;
  for (const entry of Object.values(images.services)) cleanImageService(entry);
  if (images.models.length === 0 && Object.keys(images.services).length === 0) delete config.images;
}

/** Lists what a service offers, with its unsaved connection. Generates nothing. */
export async function loadImageModels(
  service: string,
  entry: ImageServiceConfig,
): Promise<ImageModelsResult> {
  const draft = { ...entry };
  cleanImageService(draft);
  try {
    const response = await requestAgent<Response>(
      { type: "images.models", service, images: { services: { [service]: draft }, models: [] } },
      30_000,
    );
    return response.result as ImageModelsResult;
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    return { ok: false, message, checked: true, models: [] };
  }
}
