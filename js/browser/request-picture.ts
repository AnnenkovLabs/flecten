import jpeg from "jpeg-js";
import type { Page } from "playwright-core";
import { downscale } from "./downscale";

/** The picture on the card that asks the person. It goes to the window, never to the model. */

const WIDTH = 640;
const QUALITY = 60;
/** What `BrowserHandoffSchema` takes. */
const MAX_BASE64 = 200_000;

/** Nothing when the page cannot be pictured: the request goes out without it. */
export async function requestPicture(page: Page): Promise<string | undefined> {
  const shot = await page
    .screenshot({ type: "jpeg", quality: 90, scale: "css", timeout: 5_000 })
    .catch(() => undefined);
  if (!shot) return undefined;
  const image = jpeg.decode(shot, { useTArray: true, formatAsRGBA: true });
  const height = Math.round((WIDTH * image.height) / image.width);
  const small = jpeg.encode(downscale(image, WIDTH, height), QUALITY).data;
  const data = Buffer.from(small).toString("base64");
  return data.length <= MAX_BASE64 ? data : undefined;
}
