import { imageMediaType } from "../core/image";
import { retryDelayMs } from "../providers/http";
import { parseRetryAfterMs } from "../providers/transport";
import type { SandboxPolicy } from "../security/sandbox";
import { isObject } from "../util/json";
import type { GeneratedImage, ImageContext, ImageErrorKind, ImageService } from "./types";
import { ImageError } from "./types";

const MAX_RESPONSE_BYTES = 200 * 1024 * 1024;
const MAX_IMAGE_BYTES = 64 * 1024 * 1024;
const MAX_REDIRECTS = 4;
const RATE_LIMIT_RETRIES = 2;
const POLL_INTERVAL_MS = 1_200;
const POLL_FAILURES = 4;
const CANCEL_TIMEOUT_MS = 5_000;

/** Codes the services themselves use for a refused prompt or picture. */
const MODERATION_CODES = new Set([
  "moderation_blocked",
  "content_policy_violation",
  "contentFilter",
  "content_filter",
  "content_moderation",
]);

/** Why the network policy keeps an address out of reach, or undefined when it does not. */
export function networkProblem(
  url: string,
  sandbox: SandboxPolicy | undefined,
): string | undefined {
  if (!URL.canParse(url)) return "the address is not a valid URL";
  const { protocol, hostname } = new URL(url);
  if (protocol !== "https:" && protocol !== "http:") return `unsupported address ${protocol}`;
  const decision = sandbox?.checkNetwork(hostname);
  return decision && !decision.allowed
    ? `network access denied for "${hostname}": ${decision.reason}`
    : undefined;
}

export interface ImageContextOptions {
  signal: AbortSignal;
  proxy?: string | undefined;
  /** Returns why an address may not be reached, or undefined when it may. */
  networkProblem(url: string): string | undefined;
  report: ImageContext["report"];
  arrived?: ImageContext["arrived"] | undefined;
}

export function createImageContext(options: ImageContextOptions): ImageContext {
  return {
    signal: options.signal,
    report: options.report,
    arrived: options.arrived ?? (() => {}),
    async cancel(url, init) {
      if (options.networkProblem(url)) return;
      const request: RequestInit & { proxy?: string } = {
        ...init,
        redirect: "manual",
        signal: AbortSignal.timeout(CANCEL_TIMEOUT_MS),
      };
      if (options.proxy) request.proxy = options.proxy;
      await fetch(url, request).catch(() => undefined);
    },
    async fetch(url, init) {
      const problem = options.networkProblem(url);
      if (problem) throw new ImageError("invalid", problem);
      const request: RequestInit & { proxy?: string } = {
        ...init,
        redirect: "manual",
        signal: options.signal,
      };
      if (options.proxy) request.proxy = options.proxy;
      try {
        return await fetch(url, request);
      } catch (error) {
        options.signal.throwIfAborted();
        throw new ImageError(
          "transient",
          `could not reach ${new URL(url).host}: ${error instanceof Error ? error.message : String(error)}`,
          { cause: error },
        );
      }
    },
  };
}

/** Runs a remote job and stops it on the service when the person cancels or time runs out. */
export async function cancellable<T>(
  context: ImageContext,
  stop: () => Promise<void>,
  work: () => Promise<T>,
): Promise<T> {
  const abort = () => void stop();
  context.signal.addEventListener("abort", abort, { once: true });
  try {
    return await work();
  } finally {
    context.signal.removeEventListener("abort", abort);
  }
}

export function sleep(ms: number, signal: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    signal.throwIfAborted();
    const abort = () => {
      clearTimeout(timer);
      reject(signal.reason);
    };
    const timer = setTimeout(() => {
      signal.removeEventListener("abort", abort);
      resolve();
    }, ms);
    signal.addEventListener("abort", abort, { once: true });
  });
}

async function readBytes(response: Response, limit: number): Promise<Buffer> {
  const chunks: Uint8Array[] = [];
  let size = 0;
  for await (const chunk of response.body ?? []) {
    size += chunk.length;
    if (size > limit)
      throw new ImageError("invalid", `the answer is larger than ${limit / 1024 / 1024} MiB`);
    chunks.push(chunk);
  }
  return Buffer.concat(chunks);
}

function kindOfStatus(status: number): ImageErrorKind {
  if (status === 401) return "auth";
  if (status === 402 || status === 429) return "quota";
  if (status === 408 || status >= 500) return "transient";
  return "invalid";
}

/** Reads the code and message out of the error shapes the supported services answer with. */
export function serviceError(body: unknown): { code?: string; message?: string } {
  if (!isObject(body)) return {};
  const source = isObject(body.error) ? body.error : body;
  const first = Array.isArray(source.detail) ? source.detail[0] : undefined;
  const text = (value: unknown) => (typeof value === "string" && value ? value : undefined);
  const code =
    text(source.code) ??
    text(source.name) ??
    (isObject(first) ? text(first.type) : undefined) ??
    text(source.error_type);
  const listed = Array.isArray(source.errors) ? text(source.errors[0]) : undefined;
  const message =
    text(source.message) ??
    (isObject(first) ? text(first.msg) : undefined) ??
    text(source.detail) ??
    text(source.error) ??
    listed;
  return { ...(code ? { code } : {}), ...(message ? { message } : {}) };
}

export function failureOf(service: ImageService, body: unknown, status?: number): ImageError {
  const { code, message } = serviceError(body);
  const kind =
    code && MODERATION_CODES.has(code)
      ? "moderation"
      : status === undefined
        ? "invalid"
        : kindOfStatus(status);
  const detail = (message ?? code ?? "no explanation").slice(0, 600);
  return new ImageError(
    kind,
    `${service.name}${status === undefined ? "" : ` answered ${status}`}: ${detail}`,
  );
}

/**
 * One authorized call. A rate limit is waited out because nothing was produced yet; any other
 * failure is returned to the agent, since repeating a paid request could charge twice.
 */
export async function send(
  context: ImageContext,
  service: ImageService,
  url: string,
  init: RequestInit,
): Promise<Response> {
  for (let attempt = 0; ; attempt += 1) {
    const response = await context.fetch(url, init);
    if (response.ok) return response;
    if (response.status >= 300 && response.status < 400)
      throw new ImageError(
        "invalid",
        `${service.name} redirected the request; set its final address in Settings`,
      );
    const text = (await readBytes(response, 1024 * 1024)).toString("utf8");
    if (response.status === 429 && attempt < RATE_LIMIT_RETRIES) {
      await sleep(
        retryDelayMs(attempt, parseRetryAfterMs(response.headers.get("retry-after"))),
        context.signal,
      );
      continue;
    }
    throw failureOf(service, parseJson(text) ?? { message: text.trim() }, response.status);
  }
}

function parseJson(text: string): unknown {
  try {
    return JSON.parse(text) as unknown;
  } catch {
    return undefined;
  }
}

export async function readJson(service: ImageService, response: Response): Promise<unknown> {
  const parsed = parseJson((await readBytes(response, MAX_RESPONSE_BYTES)).toString("utf8"));
  if (parsed === undefined)
    throw new ImageError("invalid", `${service.name} answered with something other than JSON`);
  return parsed;
}

export async function postJson(
  context: ImageContext,
  service: ImageService,
  url: string,
  headers: Record<string, string>,
  body: unknown,
): Promise<unknown> {
  const response = await send(context, service, url, {
    method: "POST",
    headers: { "content-type": "application/json", ...headers },
    body: JSON.stringify(body),
  });
  return readJson(service, response);
}

/** Asks until `read` returns a value. A few failed polls in a row do not lose a paid picture. */
export async function poll<T>(
  context: ImageContext,
  service: ImageService,
  url: string,
  headers: Record<string, string>,
  read: (body: unknown) => T | undefined,
): Promise<T> {
  let failures = 0;
  for (;;) {
    let body: unknown;
    try {
      body = await readJson(service, await send(context, service, url, { headers }));
      failures = 0;
    } catch (error) {
      if (!(error instanceof ImageError) || error.kind !== "transient") throw error;
      failures += 1;
      if (failures >= POLL_FAILURES) throw error;
    }
    const done = body === undefined ? undefined : read(body);
    if (done !== undefined) return done;
    await sleep(POLL_INTERVAL_MS, context.signal);
  }
}

/** The key only ever goes to the service itself, never to an address found in its answer. */
export function sameHost(service: ImageService, url: string, domain?: string): boolean {
  const target = new URL(url);
  const own = new URL(service.baseUrl);
  if (target.origin === own.origin) return true;
  return (
    domain !== undefined &&
    target.protocol === "https:" &&
    own.hostname.endsWith(`.${domain}`) &&
    target.hostname.endsWith(`.${domain}`)
  );
}

export function decodeImage(data: string): GeneratedImage {
  const comma = data.startsWith("data:") ? data.indexOf(",") : -1;
  return imageOf(Buffer.from(data.slice(comma + 1), "base64"));
}

export function imageOf(bytes: Buffer): GeneratedImage {
  const mediaType = imageMediaType(bytes);
  if (!mediaType)
    throw new ImageError("empty", "the service returned a file that is not a picture");
  return { bytes, mediaType };
}

/** Fetches a result link without credentials. Links expire, so this runs right away. */
export async function download(
  context: ImageContext,
  service: ImageService,
  link: string,
): Promise<GeneratedImage> {
  const arrived = (image: GeneratedImage) => {
    context.arrived();
    return image;
  };
  if (link.startsWith("data:")) return arrived(decodeImage(link));
  let url = link;
  for (let hop = 0; hop <= MAX_REDIRECTS; hop += 1) {
    if (!URL.canParse(url)) throw new ImageError("invalid", "the picture link is not a valid URL");
    if (new URL(url).protocol !== "https:" && !sameHost(service, url))
      throw new ImageError("invalid", `refused an insecure picture link to ${new URL(url).host}`);
    const response = await context.fetch(url);
    const next = response.headers.get("location");
    if (response.status >= 300 && response.status < 400 && next) {
      await response.body?.cancel();
      url = new URL(next, url).href;
      continue;
    }
    if (!response.ok)
      throw new ImageError(
        kindOfStatus(response.status),
        `the finished picture could not be downloaded (${response.status})`,
      );
    return arrived(imageOf(await readBytes(response, MAX_IMAGE_BYTES)));
  }
  throw new ImageError("invalid", "too many redirects while downloading the picture");
}

/** Runs one request per picture at once and keeps whatever arrived. */
export async function each(
  context: ImageContext,
  count: number,
  make: (index: number) => Promise<GeneratedImage>,
): Promise<{ images: GeneratedImage[]; notes: string[] }> {
  const settled = await Promise.allSettled(
    Array.from({ length: count }, async (_, i) => {
      const image = await make(i);
      context.arrived();
      return image;
    }),
  );
  const images = settled.flatMap((item) => (item.status === "fulfilled" ? [item.value] : []));
  const failed = settled.flatMap((item) => (item.status === "rejected" ? [item.reason] : []));
  if (images.length === 0) throw failed[0];
  return {
    images,
    notes: failed.map(
      (error) => `One picture failed: ${error instanceof Error ? error.message : String(error)}`,
    ),
  };
}
