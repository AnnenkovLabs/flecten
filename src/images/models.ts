import { z } from "zod";
import { readJson, send } from "./http";
import { type ImageContext, ImageError, type ImageService } from "./types";

const unsupportedOpenAiLists = new Set(["seedream", "recraft", "minimax"]);
const openAiSchema = z.looseObject({
  data: z.array(z.looseObject({ id: z.string(), name: z.string().nullish() })),
});
const chatSchema = z.looseObject({
  data: z.array(
    openAiSchema.shape.data.element.extend({
      architecture: z
        .looseObject({
          output_modalities: z.array(z.string()).nullish(),
        })
        .nullish(),
    }),
  ),
});
const geminiSchema = z.looseObject({
  models: z.array(
    z.looseObject({
      name: z.string(),
      displayName: z.string().optional(),
      supportedGenerationMethods: z.array(z.string()).optional(),
    }),
  ),
});
const replicateSchema = z.looseObject({
  models: z.array(z.looseObject({ owner: z.string(), name: z.string() })),
});
const comfySchema = z.looseObject({
  CheckpointLoaderSimple: z.looseObject({
    input: z.looseObject({
      required: z.looseObject({ ckpt_name: z.tuple([z.array(z.string())], z.unknown()) }),
    }),
  }),
});
const automaticSchema = z.array(z.looseObject({ title: z.string() }));

export async function listImageModels(
  service: ImageService,
  context: ImageContext,
): Promise<{ checked: boolean; models: Array<{ id: string; name: string }> }> {
  async function get<T>(
    path: string,
    schema: z.ZodType<T>,
    auth: Record<string, string> = {},
  ): Promise<T> {
    const response = await send(context, service, `${service.baseUrl}${path}`, {
      headers: { ...auth, ...service.headers },
    });
    const parsed = schema.safeParse(await readJson(service, response));
    if (!parsed.success)
      throw new ImageError("invalid", `${service.name} answered in an unexpected format`);
    return parsed.data;
  }

  const bearer = { authorization: `Bearer ${service.apiKey ?? ""}` };
  let models: Array<{ id: string; name: string }>;
  switch (service.protocol) {
    case "openai-images": {
      if (service.dialect.azure || unsupportedOpenAiLists.has(service.id))
        return { checked: false, models: [] };
      const { data } = await get(service.dialect.modelsPath ?? "/models", openAiSchema, bearer);
      models = data.map(({ id, name }) => ({ id, name: name || id }));
      break;
    }
    case "openai-responses": {
      const { data } = await get("/models", openAiSchema, bearer);
      models = data.map(({ id, name }) => ({ id, name: name || id }));
      break;
    }
    case "openai-chat": {
      const { data } = await get("/models", chatSchema, bearer);
      models = data
        .filter(({ architecture }) => architecture?.output_modalities?.includes("image") ?? true)
        .map(({ id, name }) => ({ id, name: name || id }));
      break;
    }
    case "gemini": {
      const result = await get("/models?pageSize=1000", geminiSchema, {
        "x-goog-api-key": service.apiKey ?? "",
      });
      models = result.models
        .filter(({ supportedGenerationMethods }) =>
          supportedGenerationMethods?.includes("generateContent"),
        )
        .map(({ name, displayName }) => {
          const id = name.startsWith("models/") ? name.slice("models/".length) : name;
          return { id, name: displayName || id };
        });
      break;
    }
    case "replicate": {
      const result = await get("/collections/text-to-image", replicateSchema, bearer);
      models = result.models.map(({ owner, name }) => {
        const id = `${owner}/${name}`;
        return { id, name: id };
      });
      break;
    }
    case "comfyui": {
      const { CheckpointLoaderSimple } = await get(
        "/object_info/CheckpointLoaderSimple",
        comfySchema,
      );
      models = CheckpointLoaderSimple.input.required.ckpt_name[0].map((id) => ({ id, name: id }));
      break;
    }
    case "automatic1111": {
      const auth = service.apiKey
        ? { authorization: `Basic ${Buffer.from(service.apiKey).toString("base64")}` }
        : undefined;
      const result = await get("/sdapi/v1/sd-models", automaticSchema, auth);
      models = result.map(({ title }) => ({ id: title, name: title }));
      break;
    }
    default:
      return { checked: false, models: [] };
  }
  return { checked: true, models: models.slice(0, 1_000) };
}
