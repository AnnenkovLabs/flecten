import { createHash } from "node:crypto";
import { loadSecrets, saveSecrets, waitForSecretWrites } from "../config/secrets";
import type { McpSecureStore } from "../mcp/oauth";

/** The existing secret backend owns encryption, locking, file permissions and fallback policy. */
export function mcpSecretStore(cwd: string, resource: string): McpSecureStore {
  const scope = createHash("sha256").update(`${cwd}\0${resource}`).digest("hex").slice(0, 32);
  const keyOf = (key: string) => `mcp.${scope}.${key}`;
  return {
    async get(key) {
      await waitForSecretWrites(cwd);
      const name = keyOf(key);
      return (await loadSecrets(cwd, [name]))[name];
    },
    set: (key, value) => saveSecrets(cwd, { [keyOf(key)]: value }),
    setMany(entries) {
      const mapped: Record<string, string> = {};
      for (const [key, value] of Object.entries(entries)) mapped[keyOf(key)] = value;
      return saveSecrets(cwd, mapped);
    },
    delete: (key) => saveSecrets(cwd, {}, { deletes: [keyOf(key)] }),
  };
}
