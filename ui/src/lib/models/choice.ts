import { splitEffort } from "../../../../shared/model-variants";
import {
  nearestReasoningEffort,
  REASONING_EFFORTS,
  type ReasoningEffort,
} from "../../../../shared/reasoning-effort";
import { formatModelName } from "../model-name";
import type { ModelInfo, ReasoningChoice } from "../types";
import { supportsReasoning } from "./reasoning-support";

type Models = Record<string, ModelInfo>;

/** One line of the picker: a model, or all the ids that are levels of one model. */
export interface ModelEntry {
  /** The id a plain choice of this line sends. */
  id: string;
  name: string;
  info: ModelInfo;
  ids: string[];
  family: string | undefined;
}

export interface LevelSet {
  levels: ReasoningEffort[];
  /** Whether "no level of our own" is a choice. */
  auto: boolean;
  toggle: boolean;
}

export interface Picked {
  model: string;
  reasoning: ReasoningChoice;
}

function named(id: string, info: ModelInfo | undefined): string {
  return info?.name && info.name !== id ? info.name : formatModelName(id);
}

/** Level ids of one base model, without the hidden ones. */
function members(models: Models, base: string): Map<ReasoningEffort, string> {
  const found = new Map<ReasoningEffort, string>();
  for (const [id, info] of Object.entries(models)) {
    const effort = info.effortOf === base && !info.disabled ? splitEffort(id)?.effort : undefined;
    if (effort) found.set(effort, id);
  }
  return found;
}

/** The base a chosen id belongs to, for a level id as well as for the bare one. */
function familyOf(models: Models, id: string): string | undefined {
  const own = models[id]?.effortOf;
  if (own) return own;
  return Object.values(models).some((info) => info.effortOf === id) ? id : undefined;
}

function ordered(levels: Iterable<ReasoningEffort>): ReasoningEffort[] {
  const set = new Set(levels);
  return REASONING_EFFORTS.filter((level) => set.has(level));
}

function entryFor(models: Models, base: string): ModelEntry | undefined {
  const found = members(models, base);
  const bare = models[base] && !models[base].disabled ? models[base] : undefined;
  const levels = ordered(found.keys());
  const id = bare ? base : found.get(nearestReasoningEffort("medium", levels) ?? "medium");
  const info = id ? models[id] : undefined;
  if (!id || !info) return undefined;
  return {
    id,
    name: bare ? named(base, bare) : formatModelName(base),
    info,
    ids: [...(bare ? [base] : []), ...levels.map((level) => found.get(level) as string)],
    family: base,
  };
}

/** Enabled models in their listed order, levels of one model folded together. */
export function listModels(models: Models): ModelEntry[] {
  const entries: ModelEntry[] = [];
  const seen = new Set<string>();
  for (const [id, info] of Object.entries(models)) {
    const base = familyOf(models, id);
    if (base) {
      const entry = seen.has(base) ? undefined : entryFor(models, base);
      seen.add(base);
      if (entry) entries.push(entry);
    } else if (!info.disabled) {
      entries.push({ id, name: named(id, info), info, ids: [id], family: undefined });
    }
  }
  return entries;
}

/** The line a chosen id belongs to, hidden or not. */
export function entryOf(models: Models, id: string): ModelEntry | undefined {
  const base = familyOf(models, id);
  const entry = base ? entryFor(models, base) : undefined;
  if (entry) return entry;
  const info = models[id];
  return info ? { id, name: named(id, info), info, ids: [id], family: undefined } : undefined;
}

export function modelLabel(
  models: Models,
  id: string,
): { name: string; level: ReasoningEffort | undefined } {
  const base = models[id]?.effortOf;
  const level = base ? splitEffort(id)?.effort : undefined;
  if (base && level) {
    const bare = models[base];
    return { name: bare ? named(base, bare) : formatModelName(base), level };
  }
  return { name: named(id, models[id]), level: undefined };
}

export function levelsOf(models: Models, id: string): LevelSet {
  const base = familyOf(models, id);
  if (base) {
    const bare = models[base] && !models[base].disabled ? models[base] : undefined;
    const own = bare?.reasoning === false ? [] : (bare?.reasoningLevels ?? []);
    const levels = ordered([...members(models, base).keys(), ...own]);
    return { levels, auto: Boolean(bare), toggle: false };
  }
  const info = models[id];
  if (!info || info.reasoning === false || info.reasoningMode === "none") {
    return { levels: [], auto: true, toggle: false };
  }
  if (info.reasoningMode === "toggle") return { levels: ["none"], auto: true, toggle: true };
  const levels: ReasoningEffort[] = info.reasoningLevels?.length
    ? info.reasoningLevels
    : ["low", "medium", "high"];
  return { levels, auto: true, toggle: false };
}

/** The level a chat is on: written into the id, or chosen beside it. */
export function levelOf(models: Models, id: string, reasoning: ReasoningChoice): ReasoningChoice {
  const pinned = models[id]?.effortOf ? splitEffort(id)?.effort : undefined;
  if (pinned) return pinned;
  return supportsReasoning(models[id], reasoning) ? reasoning : "auto";
}

/** What to send for a level of the model behind `id`. */
export function pickLevel(models: Models, id: string, level: ReasoningChoice): Picked {
  const base = familyOf(models, id);
  if (!base) return { model: id, reasoning: supportsReasoning(models[id], level) ? level : "auto" };
  const found = members(models, base);
  const bare = models[base] && !models[base].disabled ? base : undefined;
  if (level === "auto")
    return { model: bare ?? entryFor(models, base)?.id ?? id, reasoning: "auto" };
  const member = found.get(level);
  const model = member ?? bare ?? id;
  return { model, reasoning: models[model]?.reasoningLevels?.includes(level) ? level : "auto" };
}

/** Choosing another model keeps the wanted level, or the nearest one it has. */
export function switchModel(models: Models, id: string, wanted: ReasoningChoice): Picked {
  const set = levelsOf(models, id);
  if (set.toggle) return { model: id, reasoning: wanted === "none" ? "none" : "auto" };
  if (wanted === "auto" && set.auto) return pickLevel(models, id, "auto");
  const level = nearestReasoningEffort(wanted === "auto" ? "medium" : wanted, set.levels);
  return pickLevel(models, id, level ?? "auto");
}
