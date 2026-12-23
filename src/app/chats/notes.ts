import { z } from "zod";
import source from "../../../prompts/models.yaml" with { type: "text" };
import { splitEffort } from "../../../shared/model-variants";
import type { HarnessConfig, ModelConfig } from "../../config/schema";
import { findFallbackModel } from "../../providers/model-identity";

const text = z.string().trim().min(1);
export const ModelNotesSchema = z
  .object({
    name: text,
    models: text.array().min(1),
    good: text.array().min(1),
    weak: text.array().min(1),
    brief: text,
    check: text,
  })
  .strict()
  .array();
export type ModelNote = z.infer<typeof ModelNotesSchema>[number];

export const MODEL_NOTES: ModelNote[] = ModelNotesSchema.parse(Bun.YAML.parse(source));

// One lookup table per note, so a match names its note whatever spelling the id has.
const tables = MODEL_NOTES.map(
  (note) => Object.fromEntries(note.models.map((id) => [id, {}])) as Record<string, ModelConfig>,
);

/** The curated note of a configured model: separators, namespace and version order may differ. */
export function noteFor(id: string, model?: ModelConfig): ModelNote | undefined {
  const target = model?.canonicalId ?? id;
  const find = (candidate: string) =>
    MODEL_NOTES[tables.findIndex((table) => findFallbackModel(table, candidate) !== undefined)];
  const base = splitEffort(target)?.base;
  return find(target) ?? (base ? find(base) : undefined);
}

export interface Address {
  provider: string;
  model: string;
  definition: ModelConfig;
}

/** Enabled tool-calling models of providers that need no key or have one; the current first. */
export function connectedModels(config: HarnessConfig): Address[] {
  const providers = Object.entries(config.providers).sort(
    ([left], [right]) => Number(right === config.provider) - Number(left === config.provider),
  );
  return providers.flatMap(([provider, definition]) => {
    const connected =
      provider === config.provider ||
      !definition.apiKeyEnv ||
      Boolean(definition.apiKey || definition.auth?.command) ||
      Boolean(process.env[definition.apiKeyEnv]?.trim());
    if (!connected) return [];
    return Object.entries(definition.models).flatMap(([model, value]) =>
      value.disabled || value.tools === false ? [] : [{ provider, model, definition: value }],
    );
  });
}

const list = (items: readonly string[]) => items.map((item) => `- ${item}`).join("\n");

/** The end of the tool description. Deterministic, so the prompt cache holds. */
export function modelNotesText(config: HarnessConfig): string {
  const models = connectedModels(config);
  const sections = MODEL_NOTES.flatMap((note) => {
    const addresses = models
      .filter((entry) => noteFor(entry.model, entry.definition) === note)
      .map((entry) => `${entry.provider}/${entry.model}`);
    if (!addresses.length) return [];
    const more = addresses.length - 4;
    return [
      [
        `## ${note.name}`,
        `Addresses: ${addresses.slice(0, 4).join(", ")}${more > 0 ? ` and ${more} more` : ""}`,
        "Good at:",
        list(note.good),
        "Weak at:",
        list(note.weak),
        `Brief: ${note.brief}`,
        `Check: ${note.check}`,
      ].join("\n"),
    ];
  });
  return [
    "Model notes:",
    ...sections,
    `Your own work in this chat runs on ${config.provider}/${config.model}.`,
  ].join("\n\n");
}
