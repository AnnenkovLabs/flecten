import { effortFamilies, splitEffort } from "../../shared/model-variants";
import type { HarnessConfig, ModelConfig, ProviderConfig } from "../config/schema";
import { findCatalogModel } from "../providers/catalog";
import { hydrateActiveModel } from "./provider-state";

/** What a level takes from its base model. Its own reasoning controls are deliberately absent. */
const INHERITED = [
  "context",
  "input",
  "output",
  "tools",
  "reasoning",
  "vision",
  "audio",
  "pdf",
  "computerUse",
  "promptCache",
  "structuredOutput",
  "temperature",
  "attachment",
  "cost",
  "knowledge",
  "releaseDate",
  "canonicalId",
  "modalities",
  "variants",
] as const satisfies readonly (keyof ModelConfig)[];

type Lookup = (id: string) => Promise<ModelConfig | undefined>;

function inherit(member: ModelConfig, base: ModelConfig): Partial<ModelConfig> {
  const filled: Record<string, unknown> = {};
  for (const key of INHERITED) {
    if (member[key] === undefined && base[key] !== undefined) filled[key] = base[key];
  }
  const context = member.context ?? base.context;
  // The schema rejects limits above the window, so a gateway's smaller window wins.
  for (const key of ["input", "output"] as const) {
    const limit = filled[key];
    if (context !== undefined && typeof limit === "number" && limit > context) delete filled[key];
  }
  return filled as Partial<ModelConfig>;
}

export async function markModelFamilies(provider: ProviderConfig, lookup: Lookup): Promise<void> {
  const ids = Object.keys(provider.models);
  const splits = ids.flatMap((id) => {
    const split = splitEffort(id);
    return split ? [{ id, base: split.base }] : [];
  });
  const found = new Map<string, ModelConfig>();
  const wanted = new Set(splits.flatMap(({ id, base }) => [id, base]));
  for (const id of wanted) {
    const known = await lookup(id);
    if (known) found.set(id, known);
  }
  const families = effortFamilies(ids, (id) => found.has(id));
  for (const id of ids) {
    const model = provider.models[id] as ModelConfig;
    const base = families.get(id);
    if (!base) {
      delete model.effortOf;
      continue;
    }
    const source = provider.models[base] ?? found.get(base);
    const filled = source ? inherit(model, source) : {};
    provider.models[id] = { ...model, ...filled, effortOf: base };
    provider.modelMetadataBaseline = {
      ...provider.modelMetadataBaseline,
      [id]: { ...provider.modelMetadataBaseline?.[id], ...filled, effortOf: base },
    };
  }
}

/** Fills in what a loaded config does not say about its models. */
export async function hydrateModels(config: HarnessConfig, cwd: string): Promise<HarnessConfig> {
  await hydrateActiveModel(config, cwd).catch(() => undefined);
  for (const provider of Object.values(config.providers)) {
    await markModelFamilies(provider, (id) =>
      findCatalogModel(cwd, id, provider.baseUrl).catch(() => undefined),
    );
  }
  return config;
}
