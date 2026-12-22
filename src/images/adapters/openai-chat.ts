import { z } from "zod";
import { download, each, postJson } from "../http";
import { type ImageAdapter, ImageError } from "../types";

const image = z.looseObject({ image_url: z.looseObject({ url: z.string() }) });
const message = z.looseObject({ images: z.array(image).nullish(), refusal: z.string().nullish() });
const answer = z.looseObject({
  choices: z.array(
    z.looseObject({ message: message.nullish(), finish_reason: z.string().nullish() }),
  ),
});

export const openAiChat: ImageAdapter = async (request, service, context) => {
  if (request.mask) throw new ImageError("invalid", `${service.name} does not accept a mask`);
  const { model, prompt, aspectRatio, resolution, quality, background } = request;
  const notes: string[] = [];
  if (quality) notes.push(`${service.name} ignored quality.`);
  if (background) notes.push(`${service.name} ignored background.`);

  const body = {
    model,
    modalities: ["image", "text"],
    messages: [
      {
        role: "user",
        content: [
          { type: "text", text: prompt },
          ...request.images.map(({ bytes, mediaType }) => ({
            type: "image_url",
            image_url: { url: `data:${mediaType};base64,${bytes.toString("base64")}` },
          })),
        ],
      },
    ],
    ...(aspectRatio || resolution
      ? {
          image_config: {
            ...(aspectRatio ? { aspect_ratio: aspectRatio } : {}),
            ...(resolution ? { image_size: resolution } : {}),
          },
        }
      : {}),
    ...request.extraBody,
  };
  const headers = {
    ...(service.apiKey ? { authorization: `Bearer ${service.apiKey}` } : {}),
    ...Object.fromEntries(new Headers(service.headers)),
  };
  const result = await each(context, request.count, async () => {
    const value = await postJson(
      context,
      service,
      `${service.baseUrl}/chat/completions`,
      headers,
      body,
    );
    const parsed = answer.safeParse(value);
    if (!parsed.success) {
      throw new ImageError("invalid", `${service.name} answered in an unexpected format`);
    }
    const choice = parsed.data.choices[0];
    const link = choice?.message?.images?.[0]?.image_url.url;
    if (link) return download(context, service, link);
    if (choice?.message?.refusal || choice?.finish_reason === "content_filter") {
      throw new ImageError("moderation", choice.message?.refusal || "content_filter");
    }
    throw new ImageError("empty", `${service.name} returned no picture`);
  });
  return { images: result.images, notes: [...notes, ...result.notes] };
};
