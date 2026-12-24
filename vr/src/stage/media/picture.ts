import { createPicture, type Surface } from "../../surface";
import type { PictureSpec } from "../protocol";

const TIMEOUT_MS = 8000;

/** Only the host loads pictures, and only from where the page itself came or from inline data. */
export async function loadPicture(
  name: string,
  url: string,
  signal: AbortSignal,
): Promise<ImageBitmap> {
  const parsed = new URL(url, location.href);
  if (
    parsed.origin !== location.origin &&
    parsed.protocol !== "data:" &&
    parsed.protocol !== "blob:"
  ) {
    throw new Error(`picture "${name}" is not from this page's origin`);
  }
  try {
    const response = await fetch(parsed, {
      signal: AbortSignal.any([signal, AbortSignal.timeout(TIMEOUT_MS)]),
    });
    if (!response.ok) throw new Error(String(response.status));
    return await createImageBitmap(await response.blob());
  } catch (error) {
    throw new Error(
      `picture "${name}" could not be loaded: ${error instanceof Error ? error.message : error}`,
    );
  }
}

export function pictureSurface(spec: PictureSpec, image: ImageBitmap): Surface {
  const [, , cw, ch] = spec.crop;
  const aspect = (ch * image.height) / (cw * image.width);
  let width = spec.width ? spec.width * 1000 : 400;
  if (!spec.width && width * aspect > 290) width = 290 / aspect;
  return createPicture({ width, image, crop: spec.crop });
}
