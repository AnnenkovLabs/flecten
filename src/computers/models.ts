import { stat } from "node:fs/promises";
import { join } from "node:path";
import { connectedModels } from "../app/chats/notes";
import { CONFIG_FILE, loadConfig } from "../config/load";

/**
 * The connected models of this profile as `provider/model`, read from its configuration and read
 * again when that file changes. Undefined while it has none or cannot be read.
 */
export function profileModels(profile: string, env: Readonly<Record<string, string | undefined>>) {
  const path = env.FLECTEN_CONFIG?.trim() || join(profile, CONFIG_FILE);
  let read: { changed: number; models: Promise<string[] | undefined> } | undefined;
  return async () => {
    const changed = (await stat(path).catch(() => undefined))?.mtimeMs;
    if (changed === undefined) return;
    if (read?.changed !== changed)
      read = {
        changed,
        models: loadConfig(profile, path)
          .then((config) =>
            connectedModels(config)
              .slice(0, 5000)
              .map(({ provider, model }) => `${provider}/${model}`),
          )
          .catch(() => undefined),
      };
    return read.models;
  };
}
