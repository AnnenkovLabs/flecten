import {
  IMAGE_SERVICES,
  type ImageServiceConfig,
  type ImageServiceInfo,
  type ImagesConfig,
  imageProtocolOf,
  imageSecretKey,
  imageServiceAddress,
} from "../../shared/image-generation";
import type { HarnessConfig } from "../config/schema";
import { imageKeyEnv, imageServiceName, resolveImageService } from "../images/service";

type Values = Record<string, string> | undefined;

export function sanitizeImages(
  images: ImagesConfig | undefined,
  maskValues: (values: Values) => void,
): void {
  for (const entry of Object.values(images?.services ?? {})) {
    delete entry.apiKey;
    maskValues(entry.headers);
  }
}

function sameDestination(
  id: string,
  input: ImageServiceConfig,
  previous: ImageServiceConfig,
): boolean {
  return (
    imageProtocolOf(id, input) === imageProtocolOf(id, previous) &&
    imageServiceAddress(id, input) === imageServiceAddress(id, previous) &&
    (input.provider ?? "") === (previous.provider ?? "") &&
    (input.proxy ?? "") === (previous.proxy ?? "")
  );
}

/** A saved key and saved headers survive an edit only while they still go to the same address. */
export function mergeImageSecrets(
  input: ImagesConfig | undefined,
  current: ImagesConfig | undefined,
  clear: readonly string[],
  mask: string,
  mergeValues: (label: string, input: Values, previous: Values) => Record<string, string>,
  rejectMasked: (label: string, input: Values) => void,
): ImagesConfig | undefined {
  if (!input) return undefined;
  const services: ImagesConfig["services"] = {};
  for (const [id, entry] of Object.entries(input.services)) {
    const label = `image service "${id}"`;
    const previous = current?.services[id];
    const same = previous !== undefined && sameDestination(id, entry, previous);
    const { apiKey: typed, ...rest } = entry;
    if (typed === mask && !(same && previous.apiKey))
      throw new Error(`${label}: enter the API key again after changing its address`);
    if (!same) rejectMasked(`${label} headers`, entry.headers);
    const cleared = clear.includes(imageSecretKey(id));
    const apiKey = cleared
      ? undefined
      : typed && typed !== mask
        ? typed
        : same
          ? previous.apiKey
          : undefined;
    services[id] = {
      ...rest,
      headers: mergeValues(`${label} headers`, entry.headers, same ? previous.headers : undefined),
      ...(apiKey ? { apiKey } : {}),
    };
  }
  return { ...input, services };
}

export function collectImageSecrets(
  images: ImagesConfig | undefined,
  values: Set<string>,
  addSecretHeaders: (values: Set<string>, headers: Values) => void,
): void {
  for (const id of serviceIds(images)) {
    const entry = images?.services[id];
    if (entry?.apiKey) values.add(entry.apiKey);
    addSecretHeaders(values, entry?.headers);
    const env = imageKeyEnv(id, entry);
    const value = env ? process.env[env]?.trim() : undefined;
    if (value) values.add(value);
  }
}

function serviceIds(images: ImagesConfig | undefined): string[] {
  return [
    ...new Set([
      ...IMAGE_SERVICES.map((service) => service.id),
      ...Object.keys(images?.services ?? {}),
    ]),
  ];
}

function ready(config: HarnessConfig, id: string): boolean {
  try {
    resolveImageService(config, id);
    return true;
  } catch {
    return false;
  }
}

export function imageServiceViews(config: HarnessConfig): ImageServiceInfo[] {
  return serviceIds(config.images).flatMap((id) => {
    const entry = config.images?.services[id];
    const protocol = imageProtocolOf(id, entry);
    if (!protocol) return [];
    const env = imageKeyEnv(id, entry);
    const keySource: ImageServiceInfo["keySource"] = entry?.provider
      ? "provider"
      : env && process.env[env]?.trim()
        ? "env"
        : entry?.apiKey
          ? "stored"
          : "none";
    return [
      { id, name: imageServiceName(id, entry), protocol, keySource, ready: ready(config, id) },
    ];
  });
}
