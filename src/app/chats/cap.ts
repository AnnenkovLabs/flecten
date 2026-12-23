import type { LedAccess } from "../../../shared/chats";
import {
  type HarnessConfig,
  PermissionsConfigSchema,
  SandboxConfigSchema,
} from "../../config/schema";
import type { SessionOptions } from "../../core/session/options";
import { PermissionEngine } from "../../security/permissions";
import { osSandboxFor, permissionRules, sandboxFor } from "../service-policy";
import { ChatLinks } from "./links";

/**
 * Chats led from another computer never get more than their leader has there: its access is
 * checked on top of the settings of this folder, and its process boundary is the stricter one.
 */
export async function ledCaps(cwd: string, base: PermissionEngine) {
  const access = new Map<string, LedAccess>();
  const engines = new Map<string, PermissionEngine>();

  /** The settings with the stricter process boundary; unchanged for every other chat. */
  function config(current: HarnessConfig, id: string | undefined): HarnessConfig {
    const cap = id ? access.get(id) : undefined;
    if (!cap) return current;
    const own = current.sandbox ?? SandboxConfigSchema.parse({});
    return {
      ...current,
      sandbox: {
        ...own,
        enabled: own.enabled || cap.sandbox.enabled,
        allowNetwork: own.allowNetwork && cap.sandbox.allowNetwork,
      },
    };
  }

  for (const link of await new ChatLinks(cwd).list())
    if (link.access) access.set(link.chat, link.access);

  return {
    config,
    set(chat: string, value: LedAccess) {
      access.set(chat, value);
      engines.delete(chat);
    },
    /** What differs in the options of a capped session; nothing for any other one. */
    options(current: HarnessConfig, id: string | undefined): Partial<SessionOptions> {
      const cap = id ? access.get(id) : undefined;
      if (!id || !cap) return {};
      let permissions = engines.get(id);
      if (!permissions) {
        const own = PermissionsConfigSchema.parse(cap.permissions);
        permissions = new PermissionEngine(
          {
            rules: permissionRules({ ...current, permissions: own }),
            destructive: own.destructive,
          },
          base,
        );
        engines.set(id, permissions);
      }
      const capped = config(current, id);
      const sandbox = sandboxFor(capped, cwd);
      const osSandbox = osSandboxFor(capped, cwd);
      return { permissions, sandbox, osSandbox, security: () => ({ sandbox, osSandbox }) };
    },
  };
}
export type LedCaps = Awaited<ReturnType<typeof ledCaps>>;
