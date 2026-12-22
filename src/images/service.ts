import {
  type ImageServiceConfig,
  imageDialectOf,
  imageProtocolOf,
  imageServiceAddress,
  imageServiceMeta,
} from "../../shared/image-generation";
import type { HarnessConfig } from "../config/schema";
import { normalizeBaseUrl } from "../providers/http";
import { resolveApiKey } from "../providers/registry";
import { ImageError, type ImageService } from "./types";

const DEFAULT_TIMEOUT_MS = 300_000;

export function imageServiceName(id: string, entry?: ImageServiceConfig): string {
  return entry?.name ?? imageServiceMeta(id)?.name ?? id;
}

export function imageKeyEnv(id: string, entry?: ImageServiceConfig): string | undefined {
  // An address the person typed in must not receive the catalog service's environment key.
  if (entry?.apiKeyEnv) return entry.apiKeyEnv;
  const meta = imageServiceMeta(id);
  return meta && (!entry?.baseUrl || !meta.baseUrl) ? meta.apiKeyEnv : undefined;
}

function sameOrigin(left: string, right: string): boolean {
  return (
    URL.canParse(left) && URL.canParse(right) && new URL(left).origin === new URL(right).origin
  );
}

/** Puts the address, key and headers of a configured service together, or says what is missing. */
export function resolveImageService(
  config: Pick<HarnessConfig, "images" | "providers">,
  id: string,
): ImageService {
  const entry = config.images?.services[id];
  const meta = imageServiceMeta(id);
  const name = imageServiceName(id, entry);
  const protocol = imageProtocolOf(id, entry);
  if (!protocol) throw new ImageError("invalid", `${name} has no API format in Settings`);

  let baseUrl = imageServiceAddress(id, entry);
  let apiKey: string | undefined;
  let headers = entry?.headers ?? {};
  let proxy = entry?.proxy;
  if (entry?.provider) {
    const shared = config.providers[entry.provider];
    if (!shared)
      throw new ImageError("auth", `${name} uses the removed provider "${entry.provider}"`);
    const address = normalizeBaseUrl(shared.baseUrl);
    // The provider's key stays on the provider's own host.
    if (!sameOrigin(address, baseUrl)) baseUrl = address;
    try {
      apiKey = resolveApiKey(entry.provider, shared);
    } catch (error) {
      throw new ImageError("auth", error instanceof Error ? error.message : String(error));
    }
    headers = { ...shared.headers, ...headers };
    proxy ??= shared.proxy;
  } else {
    const env = imageKeyEnv(id, entry);
    apiKey = (env && process.env[env]?.trim()) || entry?.apiKey;
  }
  if (!baseUrl) throw new ImageError("invalid", `${name} needs an address in Settings`);
  if (!apiKey && meta?.key === "required" && Object.keys(headers).length === 0)
    throw new ImageError("auth", `${name} needs an API key in Settings`);
  return {
    id,
    name,
    protocol,
    dialect: imageDialectOf(id),
    baseUrl,
    headers,
    timeoutMs: entry?.timeoutMs ?? DEFAULT_TIMEOUT_MS,
    ...(apiKey ? { apiKey } : {}),
    ...(proxy ? { proxy } : {}),
    ...(entry?.chatModel ? { chatModel: entry.chatModel } : {}),
    ...(entry?.workflow ? { workflow: entry.workflow } : {}),
  };
}
