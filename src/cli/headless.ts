import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { applyAccessMode } from "../../shared/access-mode";
import { productEnv } from "../../shared/environment.cjs";
import { saveProjectTrust } from "../app/project-trust";
import { loadConfig } from "../config/load";
import {
  CheckpointsConfigSchema,
  type HarnessConfig,
  ProviderConfigSchema,
  SandboxConfigSchema,
} from "../config/schema";
import type { CliOptions } from "./index";

export function buildHeadlessConfig(base: HarnessConfig, opts: CliOptions): HarnessConfig {
  const next = structuredClone(base);
  next.conversation = { ...next.conversation, enabled: !opts.singleSession };
  next.catalog = { ...next.catalog, autoRefresh: false };

  if (opts.accessMode) {
    applyAccessMode(next, opts.accessMode);
  }
  if (opts.noSandbox) {
    next.sandbox = SandboxConfigSchema.parse({ ...(next.sandbox ?? {}), enabled: false });
  }
  if (opts.noCheckpoints) {
    const checkpoints = next.checkpoints ?? CheckpointsConfigSchema.unwrap().parse({});
    next.checkpoints = { ...checkpoints, shell: false };
  }
  if (opts.noTelemetry) {
    next.telemetry = { ...next.telemetry, enabled: false };
  }
  if (opts.benchmark) {
    next.skills = { sources: [], builtin: false };
  } else if (opts.headless) {
    next.skills = {
      sources: next.skills?.sources ?? [
        "project-agents",
        "project-claude",
        "project-flecten",
        "user-agents",
        "user-claude",
        "user-flecten",
      ],
      builtin: false,
      ...(next.skills?.trust ? { trust: next.skills.trust } : {}),
    };
  }
  if (opts.maxTurns !== undefined) {
    next.loop = { ...next.loop, maxTurns: opts.maxTurns };
  }
  if (opts.maxCostUsd !== undefined || opts.timeoutMs !== undefined) {
    next.budgets = {
      ...next.budgets,
      ...(opts.maxCostUsd !== undefined ? { maxCostUsd: opts.maxCostUsd } : {}),
      ...(opts.timeoutMs !== undefined ? { maxWallClockMs: opts.timeoutMs } : {}),
    };
  }
  if (opts.provider) next.provider = opts.provider;
  if (opts.model) next.model = opts.model;
  if (opts.reasoning) next.reasoning = opts.reasoning;

  if (opts.baseUrl) {
    const provider = next.providers[next.provider];
    if (provider) {
      provider.baseUrl = opts.baseUrl;
    } else {
      next.providers[next.provider] = ProviderConfigSchema.parse({
        protocol: "openai-chat",
        baseUrl: opts.baseUrl,
        ...(opts.apiKey ? { apiKey: opts.apiKey } : {}),
      });
    }
  }
  if (opts.apiKey && next.providers[next.provider]) {
    const target = next.providers[next.provider];
    if (target) {
      target.apiKey = opts.apiKey;
      delete target.apiKeyEnv;
    }
  }
  return next;
}

const ENV_KEYS = [
  "FLECTEN_STATE_DIR",
  "FLECTEN_CLI_HEADLESS",
  "FLECTEN_HEADLESS",
  "FLECTEN_BENCHMARK",
  "FLECTEN_NO_CRITIC",
  "FLECTEN_ARCHETYPE",
  "FLECTEN_NO_MEMORY",
  "FLECTEN_TELEMETRY",
  "FLECTEN_CONFIG",
  "FLECTEN_PROFILE",
  "FLECTEN_PROVIDER",
  "FLECTEN_MODEL",
  "FLECTEN_BASE_URL",
  "FLECTEN_API_KEY",
  "FLECTEN_REASONING",
] as const;

export interface PreparedHeadlessRun {
  cleanup(): Promise<void>;
}

export async function prepareHeadlessRun(opts: CliOptions): Promise<PreparedHeadlessRun> {
  const savedEnv = new Map<string, string | undefined>();
  for (const key of ENV_KEYS) savedEnv.set(key, process.env[key]);

  let tempDir: string | undefined;
  const cleanup = async () => {
    for (const [key, value] of savedEnv) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
    if (tempDir) {
      rmSync(tempDir, { recursive: true, force: true });
      tempDir = undefined;
    }
  };

  try {
    if (opts.stateDir) {
      mkdirSync(opts.stateDir, { recursive: true });
      process.env.FLECTEN_STATE_DIR = opts.stateDir;
    }
    if (opts.mode !== "headless") {
      return { cleanup };
    }

    process.env.FLECTEN_CLI_HEADLESS = "1";
    if (opts.headless || opts.benchmark) process.env.FLECTEN_HEADLESS = "1";
    if (opts.benchmark) process.env.FLECTEN_BENCHMARK = "1";
    if (opts.noCritic) process.env.FLECTEN_NO_CRITIC = "1";
    if (opts.archetype) process.env.FLECTEN_ARCHETYPE = opts.archetype;
    if (opts.noMemory) process.env.FLECTEN_NO_MEMORY = "1";
    if (opts.noTelemetry) process.env.FLECTEN_TELEMETRY = "0";
    if (opts.provider) process.env.FLECTEN_PROVIDER = opts.provider;
    if (opts.model) process.env.FLECTEN_MODEL = opts.model;
    if (opts.baseUrl) process.env.FLECTEN_BASE_URL = opts.baseUrl;
    if (opts.apiKey) process.env.FLECTEN_API_KEY = opts.apiKey;
    if (opts.reasoning) process.env.FLECTEN_REASONING = opts.reasoning;

    const base = await loadConfig(opts.cwd, productEnv("CONFIG"));
    const resolved = buildHeadlessConfig(base, opts);
    if (!opts.stateDir) tempDir = mkdtempSync(join(tmpdir(), "flecten-cli-"));
    const configDir = opts.stateDir ?? tempDir;
    if (!configDir) throw new Error("Failed to resolve headless config directory");
    const configFile = join(configDir, "headless.config.json");
    writeFileSync(configFile, `${JSON.stringify(resolved, null, 2)}\n`, { mode: 0o600 });
    process.env.FLECTEN_CONFIG = configFile;
    process.env.FLECTEN_PROFILE = dirname(configFile);

    if (opts.accessMode === "full" || opts.benchmark) {
      saveProjectTrust(opts.cwd, opts.cwd, "trusted");
    }
    return { cleanup };
  } catch (error) {
    await cleanup();
    throw error;
  }
}
