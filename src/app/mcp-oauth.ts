import { createHash } from "node:crypto";
import { productEnv } from "../../shared/environment.cjs";
import { loadSecrets, saveSecrets, waitForSecretWrites } from "../config/secrets";
import type { McpSecureStore } from "../mcp/oauth";

function scopeOf(owner: string, resource: string): string {
  return createHash("sha256").update(`${owner}\0${resource}`).digest("hex").slice(0, 32);
}

/**
 * The existing secret backend owns encryption, locking, file permissions and fallback policy.
 * A sign-in is kept with the settings profile, so one covers every project. Older tokens were
 * kept per folder and are still read from there.
 */
export function mcpSecretStore(cwd: string, serverId: string, resource: string): McpSecureStore {
  const home = productEnv("PROFILE")?.trim() || cwd;
  const scope = scopeOf(serverId, resource);
  const former = scopeOf(cwd, resource);
  const keyOf = (key: string) => `mcp.${scope}.${key}`;
  const read = async (directory: string, name: string) => {
    await waitForSecretWrites(directory);
    return (await loadSecrets(directory, [name]))[name];
  };
  return {
    async get(key) {
      const current = await read(home, keyOf(key));
      // Every per-folder token was saved before any sign-out, so none survives one.
      if (current !== undefined || (await read(home, keyOf("signedOutAt")))) return current;
      return read(cwd, `mcp.${former}.${key}`);
    },
    signedOut: () => saveSecrets(home, { [keyOf("signedOutAt")]: String(Date.now()) }),
    set: (key, value) => saveSecrets(home, { [keyOf(key)]: value }),
    setMany(entries) {
      const mapped: Record<string, string> = {};
      for (const [key, value] of Object.entries(entries)) mapped[keyOf(key)] = value;
      return saveSecrets(home, mapped);
    },
    async delete(key) {
      await saveSecrets(home, {}, { deletes: [keyOf(key)] });
      await saveSecrets(cwd, {}, { deletes: [`mcp.${former}.${key}`] });
    },
  };
}
