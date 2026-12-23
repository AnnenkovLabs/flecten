import { z } from "zod";
import { modelChoiceError } from "../../../config/model-roles";
import { type HarnessConfig, HarnessConfigSchema } from "../../../config/schema";
import { REASONING_EFFORTS } from "../../../core/types/reasoning";

export const SETTING_SECTIONS = ["general", "models", "history", "tools"] as const;
export type SettingSection = (typeof SETTING_SECTIONS)[number];

type Value =
  | { type: "choice"; options: readonly string[] }
  | { type: "flag" }
  | { type: "number"; min: number; max: number }
  | { type: "text" }
  /** A provider and model pair kept in the object at the setting's path. */
  | { type: "model"; unset?: "remove" | "blank"; role?: boolean };

export interface Setting {
  section: SettingSection;
  about: string;
  path: readonly string[];
  value: Value;
  /** What an absent value means. */
  fallback?: string;
  /** `default` removes the value and returns to the built-in behaviour. */
  removable?: boolean;
}

const flag = { type: "flag" } as const;
const choice = (...options: string[]) => ({ type: "choice", options }) as const;
const number = (min: number, max = Number.MAX_SAFE_INTEGER) =>
  ({ type: "number", min, max }) as const;
const role = { type: "model", unset: "remove", role: true } as const;

function entry(
  section: SettingSection,
  key: string,
  about: string,
  value: Value,
  extra: Partial<Pick<Setting, "path" | "fallback" | "removable">> = {},
): [string, Setting] {
  return [key, { section, about, value, path: key.split("."), ...extra }];
}

/**
 * The only settings an agent may write. Access mode, permissions, sandbox, trust, hooks, MCP
 * commands, modules and provider keys or addresses are deliberately absent: this list is what
 * protects the person from an agent that was talked into something.
 */
export const SETTABLE: ReadonlyMap<string, Setting> = new Map([
  entry(
    "general",
    "ui.sendShortcut",
    "Key that sends a message",
    choice("enter", "modifier-enter"),
  ),
  entry("general", "ui.followUpBehavior", "A message sent while working", choice("queue", "steer")),
  entry("general", "sessions.autoResume", "Resume a run a crash interrupted", flag),
  entry("general", "sessions.maxConcurrent", "Tasks running at the same time", number(1, 16)),
  entry(
    "general",
    "voice.engine",
    "Speech recognition engine",
    choice("api", "faster-whisper", "vosk"),
    {
      fallback: "api",
    },
  ),
  entry("general", "voice.language", "Spoken language", choice("auto", "ru", "uk", "en"), {
    fallback: "auto",
  }),
  entry("models", "model", "Main model for new chats", { type: "model" }, { path: [] }),
  entry("models", "reasoning", "Reasoning level of the main model", choice(...REASONING_EFFORTS), {
    removable: true,
  }),
  entry("models", "conversation.enabled", "Separate Talker and Worker agents", flag, {
    fallback: "true",
  }),
  entry("models", "conversation.talker", "Talker model", role),
  entry("models", "conversation.worker", "Worker model", role),
  entry("models", "twin.model", "Twin model", role),
  entry("models", "skills.scout.enabled", "Pick skills for each task in the background", flag, {
    fallback: "true",
  }),
  entry("models", "skills.scout.model", "Model that picks skills", role),
  entry("models", "smallTasks", "Model for titles and other small tasks", {
    type: "model",
    unset: "blank",
  }),
  entry("models", "vision", "Model that describes images", { type: "model", unset: "blank" }),
  entry("models", "translation.enabled", "Translate between the person and the model", flag, {
    fallback: "false",
  }),
  entry(
    "models",
    "translation.model",
    "Translation model",
    { type: "model" },
    { path: ["translation"] },
  ),
  entry(
    "models",
    "translation.language",
    "Reply language, auto or a BCP 47 tag",
    { type: "text" },
    {
      fallback: "auto",
    },
  ),
  entry(
    "models",
    "translation.timeoutMs",
    "Translation timeout in milliseconds",
    number(1000, 120_000),
    {
      fallback: "60000",
    },
  ),
  entry("history", "checkpoints.shell", "Snapshots around shell commands", flag),
  entry("history", "checkpoints.keep", "Snapshots kept", number(1, 10_000)),
  entry("history", "checkpoints.maxAgeDays", "Days a snapshot is kept", number(1, 365)),
  entry("history", "checkpoints.maxFiles", "Files in one snapshot", number(1, 20_000)),
  entry("history", "checkpoints.maxMegabytes", "Megabytes in one snapshot", number(1, 4096)),
  entry("history", "sessions.retentionDays", "Days a chat is kept", number(1)),
  entry("history", "sessions.maxSessions", "Chats kept", number(1)),
  entry("history", "sessions.trashDays", "Days a deleted chat stays in the trash", number(0)),
  entry("tools", "terminal.scrollback", "Lines a terminal remembers", number(1, 100_000)),
  entry(
    "tools",
    "terminal.commandTimeoutMs",
    "Wait for a terminal command, milliseconds",
    number(1, 600_000),
  ),
  entry(
    "tools",
    "terminal.jobTimeoutMs",
    "Longest a background command runs, milliseconds",
    number(1),
    {
      removable: true,
    },
  ),
  entry("tools", "terminal.notifyOnExit", "Notify when a background command ends", flag),
  entry("tools", "tools.maxOutputBytes", "Tool output limit in bytes", number(1)),
  entry("tools", "tools.maxOutputLines", "Tool output limit in lines", number(1)),
  entry("tools", "tools.bashTimeoutMs", "bash timeout in milliseconds", number(1)),
  entry("tools", "tools.readLimitLines", "Lines one read returns", number(1)),
]);

type Node = Record<string, unknown>;

function at(config: unknown, path: readonly string[]): unknown {
  return path.reduce<unknown>((node, key) => (node as Node | undefined)?.[key], config);
}

/** The value as `settings_read` prints it and `currentValue` must repeat it. */
export function current(config: HarnessConfig, setting: Setting): string {
  const value = at(config, setting.path);
  if (setting.value.type === "model") {
    const pair = value as { provider?: string; model?: string } | undefined;
    return pair?.model ? `${pair.provider || config.provider}/${pair.model}` : "default";
  }
  return value === undefined ? (setting.fallback ?? "default") : String(value);
}

export function allowed({ value, removable }: Setting): string {
  const reset = removable || (value.type === "model" && value.unset) ? ", or default" : "";
  if (value.type === "choice") return `${value.options.join(", ")}${reset}`;
  if (value.type === "flag") return "true or false";
  if (value.type === "number")
    return value.max === Number.MAX_SAFE_INTEGER
      ? `a whole number from ${value.min}${reset}`
      : `a whole number from ${value.min} to ${value.max}${reset}`;
  if (value.type === "model") return `provider and model of a configured model${reset}`;
  return "text";
}

export interface Change {
  value?: string | undefined;
  provider?: string | undefined;
  model?: string | undefined;
}

export function requested(setting: Setting, change: Change): string {
  if (setting.value.type === "model" && change.value === undefined)
    return `${change.provider}/${change.model}`;
  return change.value ?? "";
}

function parsed(setting: Setting, raw: string): unknown {
  const { value } = setting;
  if (value.type === "flag") {
    const result = z.enum(["true", "false"]).safeParse(raw);
    return result.success ? result.data === "true" : undefined;
  }
  if (value.type === "number") {
    const number = Number(raw);
    return raw.trim() && Number.isSafeInteger(number) && number >= value.min && number <= value.max
      ? number
      : undefined;
  }
  if (value.type === "choice") return value.options.includes(raw) ? raw : undefined;
  return raw || undefined;
}

/** A copy of the config with that one setting changed, checked against the config schema. */
export function changed(config: HarnessConfig, key: string, change: Change): HarnessConfig {
  const setting = SETTABLE.get(key);
  if (!setting) throw new Error(`${key} cannot be set here.`);
  const next = structuredClone(config) as unknown as Node;
  const wrong = () => new Error(`${key} takes ${allowed(setting)}.`);
  const model = setting.value.type === "model" ? setting.value : undefined;
  const path = model ? [...setting.path] : setting.path.slice(0, -1);
  const last = setting.path.at(-1) as string;
  const reset = change.value === "default" && (setting.removable || model?.unset !== undefined);
  let node = next;
  for (const step of model?.unset === "remove" ? path.slice(0, -1) : path) {
    node[step] ??= {};
    node = node[step] as Node;
  }
  if (model) {
    const pair = { provider: change.provider ?? "", model: change.model ?? "" };
    if (!reset) {
      if (!pair.provider || !pair.model || change.value !== undefined) throw wrong();
      const problem = model.role
        ? modelChoiceError(config, pair)
        : configured(config, pair.provider, pair.model);
      if (problem) throw new Error(`${key}: ${problem}. See settings_read section models.`);
    }
    if (model.unset === "remove") {
      if (reset) delete node[last];
      else node[last] = pair;
    } else {
      delete node.variant;
      // The main reasoning level is a setting of its own; the others describe the old model.
      if (setting.path.length) delete node.reasoning;
      Object.assign(node, reset ? { provider: "", model: "" } : pair);
    }
  } else if (reset) {
    delete node[last];
  } else {
    const value = change.value === undefined ? undefined : parsed(setting, change.value);
    if (value === undefined) throw wrong();
    node[last] = value;
  }
  const result = HarnessConfigSchema.safeParse(next);
  if (!result.success)
    throw new Error(
      `${key} was not accepted: ${result.error.issues.map((issue) => `${issue.path.join(".")}: ${issue.message}`).join("; ")}`,
    );
  return next as unknown as HarnessConfig;
}

function configured(config: HarnessConfig, provider: string, model: string): string | undefined {
  const known = config.providers[provider];
  if (!known) return `unknown provider: ${provider}`;
  const entry = known.models[model];
  if (!entry && Object.keys(known.models).length > 0)
    return `unknown model for ${provider}: ${model}`;
  if (entry?.disabled) return `model is disabled: ${model}`;
}
