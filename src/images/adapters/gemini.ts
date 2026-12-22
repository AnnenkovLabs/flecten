import { z } from "zod";
import { decodeImage, each, postJson } from "../http";
import { type ImageAdapter, ImageError } from "../types";

const part = z.looseObject({
  inlineData: z.looseObject({ data: z.string() }).optional(),
  thought: z.boolean().optional(),
  text: z.string().optional(),
});
const candidate = z.looseObject({
  finishReason: z.string().optional(),
  content: z.looseObject({ parts: z.array(part).optional() }).optional(),
});
const answer = z.looseObject({
  candidates: z.array(candidate).optional(),
  promptFeedback: z.looseObject({ blockReason: z.string().optional() }).optional(),
});
const REFUSALS = new Set([
  "SAFETY",
  "IMAGE_SAFETY",
  "PROHIBITED_CONTENT",
  "IMAGE_PROHIBITED_CONTENT",
  "BLOCKLIST",
  "IMAGE_RECITATION",
  "RECITATION",
]);

export const gemini: ImageAdapter = async (request, service, context) => {
  if (request.mask) throw new ImageError("invalid", `${service.name} does not accept a mask`);
  const { model, prompt, aspectRatio, resolution, quality, background } = request;
  const notes: string[] = [];
  if (quality) notes.push(`${service.name} ignored quality.`);
  if (background) notes.push(`${service.name} ignored background.`);

  const body = {
    contents: [
      {
        role: "user",
        parts: [
          { text: prompt },
          ...request.images.map(({ mediaType, bytes }) => ({
            inlineData: { mimeType: mediaType, data: bytes.toString("base64") },
          })),
        ],
      },
    ],
    generationConfig: {
      responseModalities: ["TEXT", "IMAGE"],
      ...(aspectRatio || resolution
        ? {
            imageConfig: {
              ...(aspectRatio ? { aspectRatio } : {}),
              ...(resolution ? { imageSize: resolution } : {}),
            },
          }
        : {}),
    },
    ...request.extraBody,
  };
  const url = `${service.baseUrl}/models/${encodeURIComponent(model)}:generateContent`;
  const headers = {
    ...(service.apiKey ? { "x-goog-api-key": service.apiKey } : {}),
    ...Object.fromEntries(new Headers(service.headers)),
  };
  const result = await each(context, request.count, async () => {
    const parsed = answer.safeParse(await postJson(context, service, url, headers, body));
    if (!parsed.success) {
      throw new ImageError("invalid", `${service.name} answered in an unexpected format`);
    }
    const { candidates = [], promptFeedback } = parsed.data;
    const blockReason = promptFeedback?.blockReason;
    if (blockReason)
      throw new ImageError("moderation", `${service.name} refused the request (${blockReason})`);

    const parts = candidates.flatMap(({ content }) => content?.parts ?? []);
    const image = parts.findLast((part) => part.thought !== true && part.inlineData);
    if (image?.inlineData) return decodeImage(image.inlineData.data);

    const finishReason = candidates
      .map((entry) => entry.finishReason)
      .find((reason) => reason && REFUSALS.has(reason));
    if (finishReason)
      throw new ImageError("moderation", `${service.name} refused the request (${finishReason})`);

    const explanation = parts
      .flatMap(({ text }) => (text ? [text] : []))
      .join(" ")
      .slice(0, 300);
    throw new ImageError(
      "empty",
      `${service.name} returned no picture${explanation ? `: ${explanation}` : ""}`,
    );
  });
  return { images: result.images, notes: [...notes, ...result.notes] };
};
