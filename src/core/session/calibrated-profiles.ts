import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import type { EditFormat, HarnessArchetype } from "./model-profile";

export interface CalibratedModelProfile {
  readonly model: string;
  readonly provider?: string | undefined;
  readonly archetype: HarnessArchetype;
  readonly editFormat: EditFormat;
  readonly pythonEditFormat: EditFormat;
  readonly calibratedAt: string;
}

interface CalibratedStore {
  version: 1;
  profiles: Record<string, CalibratedModelProfile>;
}

const CACHE_TTL_MS = 10_000;
const VALID_ARCHETYPES = new Set<string>(["frontier-minimal", "structured-open", "guided-small"]);
const VALID_EDIT_FORMATS = new Set<string>(["apply_patch", "edit", "hashline"]);

let cachedPath: string | undefined;
let cachedAt = 0;
let cachedStore: CalibratedStore | undefined;

export function calibratedProfilesPath(stateDir?: string): string {
  const envDir = stateDir?.trim() || process.env.FLECTEN_STATE_DIR?.trim();
  if (envDir) return join(resolve(envDir), "calibrated-profiles.json");
  return join(homedir(), ".flecten", "calibrated-profiles.json");
}

export function calibratedProfileKey(modelId: string, providerId?: string): string {
  const model = modelId.trim().toLowerCase();
  const provider = providerId?.trim().toLowerCase();
  return provider ? `${provider}/${model}` : model;
}

function isValidProfile(value: unknown): value is CalibratedModelProfile {
  if (value === null || typeof value !== "object") return false;
  const record = value as Record<string, unknown>;
  return (
    typeof record.model === "string" &&
    record.model.trim().length > 0 &&
    (record.provider === undefined || typeof record.provider === "string") &&
    typeof record.archetype === "string" &&
    VALID_ARCHETYPES.has(record.archetype) &&
    typeof record.editFormat === "string" &&
    VALID_EDIT_FORMATS.has(record.editFormat) &&
    typeof record.pythonEditFormat === "string" &&
    VALID_EDIT_FORMATS.has(record.pythonEditFormat) &&
    typeof record.calibratedAt === "string"
  );
}

function readStore(filePath: string): CalibratedStore {
  const now = Date.now();
  if (cachedStore && cachedPath === filePath && now - cachedAt < CACHE_TTL_MS) {
    return cachedStore;
  }
  const empty: CalibratedStore = { version: 1, profiles: {} };
  if (!existsSync(filePath)) {
    cachedPath = filePath;
    cachedAt = now;
    cachedStore = empty;
    return empty;
  }
  try {
    const raw = JSON.parse(readFileSync(filePath, "utf8")) as {
      profiles?: Record<string, unknown>;
    };
    const profiles: Record<string, CalibratedModelProfile> = {};
    if (raw && typeof raw === "object" && raw.profiles && typeof raw.profiles === "object") {
      for (const [key, entry] of Object.entries(raw.profiles)) {
        if (isValidProfile(entry)) profiles[key.toLowerCase()] = entry;
      }
    }
    const store: CalibratedStore = { version: 1, profiles };
    cachedPath = filePath;
    cachedAt = now;
    cachedStore = store;
    return store;
  } catch {
    cachedPath = filePath;
    cachedAt = now;
    cachedStore = empty;
    return empty;
  }
}

export function clearCalibratedProfileCache(): void {
  cachedPath = undefined;
  cachedAt = 0;
  cachedStore = undefined;
}

export function loadCalibratedProfile(
  modelId?: string,
  providerId?: string,
  stateDir?: string,
): CalibratedModelProfile | undefined {
  if (!modelId || modelId.trim().length === 0) return undefined;
  const store = readStore(calibratedProfilesPath(stateDir));
  if (providerId) {
    const exact = store.profiles[calibratedProfileKey(modelId, providerId)];
    if (exact) return exact;
  }
  return store.profiles[calibratedProfileKey(modelId)];
}

export function saveCalibratedProfile(
  profile: CalibratedModelProfile,
  stateDir?: string,
): CalibratedModelProfile {
  const filePath = calibratedProfilesPath(stateDir);
  const store = readStore(filePath);
  const key = calibratedProfileKey(profile.model, profile.provider);
  const next: CalibratedStore = {
    version: 1,
    profiles: {
      ...store.profiles,
      [key]: profile,
    },
  };
  mkdirSync(dirname(filePath), { recursive: true });
  writeFileSync(filePath, `${JSON.stringify(next, null, 2)}\n`, { mode: 0o600 });
  cachedPath = filePath;
  cachedAt = Date.now();
  cachedStore = next;
  return profile;
}
