import { decodeEncodedImage, encodePng } from "../providers/image-codec";
import { ImageError, type ImageInput } from "./types";

export function whiteMask(mask: ImageInput): ImageInput {
  let decoded: ReturnType<typeof decodeEncodedImage>;
  try {
    decoded =
      mask.mediaType === "image/png" ? decodeEncodedImage(mask.bytes, mask.mediaType) : undefined;
  } catch {
    decoded = undefined;
  }
  if (!decoded) {
    throw new ImageError(
      "invalid",
      "the mask must be a PNG with transparent pixels where the picture may change",
    );
  }

  const { data } = decoded;
  for (let offset = 0; offset < data.length; offset += 4) {
    const grey = 255 - (data[offset + 3] ?? 255);
    data[offset] = grey;
    data[offset + 1] = grey;
    data[offset + 2] = grey;
    data[offset + 3] = 255;
  }
  return { ...mask, bytes: encodePng(decoded) };
}
