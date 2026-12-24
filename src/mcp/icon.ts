import { readFile, stat } from "node:fs/promises";
import { extname, isAbsolute } from "node:path";

const TYPES = new Set([
  "image/png",
  "image/jpeg",
  "image/webp",
  "image/svg+xml",
  "image/x-icon",
  "image/vnd.microsoft.icon",
]);
const FILES: Record<string, string> = {
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".jpeg": "image/jpeg",
  ".webp": "image/webp",
  ".svg": "image/svg+xml",
};
const MAX_BYTES = 128 * 1024;
/** Extensions and registry entries carry large app icons. */
const MAX_FILE = 1024 * 1024;
const MAX_TOOL_ICON = 32 * 1024;
const MAX_ATTEMPTS = 3;

export interface McpIconSource {
  src: string;
  theme?: string | undefined;
}

function inlineIcon(src: string, limit: number): string | undefined {
  if (src.length > limit) return undefined;
  const allowed = [...TYPES].some(
    (type) => src.startsWith(`data:${type};`) || src.startsWith(`data:${type},`),
  );
  return allowed ? src : undefined;
}

/** Tool icons are never downloaded: only one the server already sent inline is shown. */
export function mcpToolIcon(icons: readonly McpIconSource[] | undefined): string | undefined {
  for (const icon of icons ?? []) {
    const inline = inlineIcon(icon.src, MAX_TOOL_ICON);
    if (inline) return inline;
  }
  return undefined;
}

async function download(src: string): Promise<string | undefined> {
  const url = new URL(src);
  if (url.protocol !== "https:" || url.username || url.password) return undefined;
  // Nothing personal goes along, so a site may send its picture from another address.
  const response = await fetch(url, {
    credentials: "omit",
    signal: AbortSignal.timeout(5000),
  });
  const type = response.headers.get("content-type")?.split(";")[0]?.trim().toLowerCase();
  if (
    !response.ok ||
    !response.url.startsWith("https:") ||
    !type ||
    !TYPES.has(type) ||
    !response.body
  ) {
    await response.body?.cancel();
    return undefined;
  }
  const chunks: Uint8Array[] = [];
  let size = 0;
  for await (const chunk of response.body) {
    size += chunk.byteLength;
    if (size > MAX_BYTES) return undefined;
    chunks.push(chunk);
  }
  return `data:${type};base64,${Buffer.concat(chunks).toString("base64")}`;
}

const SERVICE_LABELS = new Set(["mcp", "api", "www", "app", "server"]);

/** The icon of the site behind an address: `mcp.example.com` belongs to `example.com`. */
export function siteIcon(address: string): string | undefined {
  const labels = URL.canParse(address) ? new URL(address).hostname.split(".") : [];
  while (labels.length > 2 && SERVICE_LABELS.has(labels[0] ?? "")) labels.shift();
  return labels.length > 1 ? `https://${labels.join(".")}/favicon.ico` : undefined;
}

/** The saved picture of a server, for one that sends none itself. */
export async function mcpSavedIcon(source: string): Promise<string | undefined> {
  if (!isAbsolute(source)) return download(source).catch(() => undefined);
  const type = FILES[extname(source).toLowerCase()];
  const info = type ? await stat(source).catch(() => undefined) : undefined;
  if (!info?.isFile() || info.size > MAX_FILE) return undefined;
  return `data:${type};base64,${(await readFile(source)).toString("base64")}`;
}

/** The first usable server icon as a `data:` URL. A missing picture is not worth a log line. */
export async function mcpIcon(
  icons: readonly McpIconSource[] | undefined,
): Promise<string | undefined> {
  const ordered = [...(icons ?? [])].sort(
    (left, right) => Number(left.theme === "light") - Number(right.theme === "light"),
  );
  for (const icon of ordered.slice(0, MAX_ATTEMPTS)) {
    const found = icon.src.startsWith("data:")
      ? inlineIcon(icon.src, Math.ceil(MAX_BYTES / 3) * 4 + 64)
      : await download(icon.src).catch(() => undefined);
    if (found) return found;
  }
  return undefined;
}
