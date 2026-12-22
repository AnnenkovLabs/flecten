import { z } from "zod";
import { frameSize } from "../frame";
import { download, failureOf, postJson } from "../http";
import { type ImageAdapter, ImageError } from "../types";

const resultSchema = z.looseObject({
  code: z.string().optional(),
  message: z.string().optional(),
  output: z
    .looseObject({
      choices: z.array(
        z.looseObject({
          message: z.looseObject({
            content: z.array(z.looseObject({ image: z.string().optional() })),
          }),
        }),
      ),
    })
    .optional(),
});

export const dashscope: ImageAdapter = async (request, service, context) => {
  if (request.mask) throw new ImageError("invalid", `${service.name} does not accept a mask`);

  const { aspectRatio, resolution } = request;
  const parameters: Record<string, unknown> = { n: request.count, watermark: false };
  if (aspectRatio || resolution) {
    const { width, height } = frameSize(aspectRatio, resolution);
    parameters.size = `${width}*${height}`;
  }
  const content = [
    ...request.images.map(({ mediaType, bytes }) => ({
      image: `data:${mediaType};base64,${bytes.toString("base64")}`,
    })),
    { text: request.prompt },
  ];
  const headers = { authorization: `Bearer ${service.apiKey ?? ""}`, ...service.headers };
  for (let index = 0; index < request.count; index += 1)
    context.report({ index, stage: "drawing" });
  const result = resultSchema.safeParse(
    await postJson(
      context,
      service,
      `${service.baseUrl}/api/v1/services/aigc/multimodal-generation/generation`,
      headers,
      {
        model: request.model,
        input: { messages: [{ role: "user", content }] },
        parameters: { ...parameters, ...request.extraBody },
      },
    ),
  );
  if (!result.success)
    throw new ImageError("invalid", `${service.name} answered in an unexpected format`);
  if (result.data.code === "DataInspectionFailed")
    throw new ImageError("moderation", failureOf(service, result.data).message);
  if (result.data.code) throw failureOf(service, result.data);

  const links = (result.data.output?.choices ?? []).flatMap(({ message }) =>
    message.content.flatMap(({ image }) => (image ? [image] : [])),
  );
  if (!links.length) throw new ImageError("empty", `${service.name} returned no picture`);
  const images = await Promise.all(links.map((url) => download(context, service, url)));
  const notes: string[] = [];
  if (request.quality) notes.push(`${service.name} ignored quality.`);
  if (request.background) notes.push(`${service.name} ignored background.`);
  return { images, notes };
};
