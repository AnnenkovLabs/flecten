import { mkdir, open, rm, stat } from "node:fs/promises";
import { basename, dirname, extname, join } from "node:path";
import { imageMediaType } from "../../core/image";
import type { GeneratedImage, ImageInput } from "../../images/types";
import type { ToolContext } from "../types";
import { mutationPath } from "../util/mutation-path";
import { ensureInside, resolveToolPath } from "../util/paths";

const MAX_INPUT_BYTES = 20 * 1024 * 1024;
const FOLDER = "generated-images";
const EXTENSIONS: Record<string, string> = {
  "image/png": ".png",
  "image/jpeg": ".jpg",
  "image/webp": ".webp",
  "image/gif": ".gif",
  "image/avif": ".avif",
};
const SLUG_LENGTH = 48;

/** A readable file name out of the first words of the prompt, in any script. */
function slug(prompt: string): string {
  let name = "";
  for (const { segment, isWordLike } of new Intl.Segmenter(undefined, {
    granularity: "word",
  }).segment(prompt)) {
    if (!isWordLike) continue;
    const next = name ? `${name}-${segment.toLowerCase()}` : segment.toLowerCase();
    if (next.length > SLUG_LENGTH) break;
    name = next;
  }
  return name || "image";
}

/** The place asked for, or a readable name in the project's folder for generated pictures. */
export async function outputPath(
  args: { path?: string | undefined; prompt: string; why?: string | undefined },
  context: ToolContext,
): Promise<string> {
  const folder = args.path === undefined ? FOLDER : args.path.endsWith("/") ? args.path : undefined;
  const wanted = folder === undefined ? (args.path as string) : join(folder, slug(args.prompt));
  const path = await mutationPath(
    context.cwd,
    wanted,
    args.why,
    context.authorizedExternalPaths ?? [],
  );
  const decision = await context.sandbox?.checkWrite(path);
  if (decision && !decision.allowed) throw new Error(decision.reason);
  const info = await stat(path).catch(() => undefined);
  return info?.isDirectory() ? join(path, slug(args.prompt)) : path;
}

export async function readInput(input: string, context: ToolContext): Promise<ImageInput> {
  const path = resolveToolPath(context.cwd, input);
  ensureInside(context.cwd, path, undefined, context.authorizedExternalPaths ?? []);
  const decision = await context.sandbox?.checkRead(path);
  if (decision && !decision.allowed) throw new Error(decision.reason);
  const info = await stat(path).catch(() => undefined);
  if (!info?.isFile()) throw new Error(`No picture at ${input}`);
  if (info.size > MAX_INPUT_BYTES) throw new Error(`${input} is larger than 20 MiB`);
  const bytes = Buffer.from(await Bun.file(path).arrayBuffer());
  const mediaType = imageMediaType(bytes);
  if (!mediaType) throw new Error(`${input} is not a PNG, JPEG, WebP, GIF or AVIF picture`);
  return { bytes, mediaType, name: basename(path) };
}

/** Saves next to whatever is already there: `name.png`, then `name-2.png`, and so on. */
export async function saveImage(base: string, image: GeneratedImage): Promise<string> {
  const known = extname(base).toLowerCase();
  const typed = known === ".jpeg" || Object.values(EXTENSIONS).includes(known);
  const stem = typed ? base.slice(0, -known.length) : base;
  const extension = EXTENSIONS[image.mediaType] ?? ".png";
  await mkdir(dirname(base), { recursive: true });
  for (let copy = 1; ; copy += 1) {
    const path = `${stem}${copy === 1 ? "" : `-${copy}`}${extension}`;
    const handle = await open(path, "wx").catch((error: NodeJS.ErrnoException) => {
      if (error.code === "EEXIST") return undefined;
      throw error;
    });
    if (!handle) continue;
    try {
      await handle.writeFile(image.bytes);
      return path;
    } catch (error) {
      await rm(path, { force: true });
      throw error;
    } finally {
      await handle.close();
    }
  }
}
