import type { ToolContext } from "../../../tools/types";
import type { CommandType } from "../../server-handlers";
import type { SettingsPayload } from "../../service-types";
import type { AgentHost } from "../host";

export const flecten = { group: "flecten", roles: ["talker"], loading: "rare" } as const;
export const reads = { ...flecten, permission: () => "read" as const };
export const writes = { ...flecten, mutating: true, permission: () => "write" as const };
export const ok = (output: string) => ({ ok: true, output });
export const chatOf = (context: ToolContext) => context.approvalSessionId ?? context.sessionId;

/** A command answered by our own process, so its reply is typed rather than parsed again. */
export async function reply<T>(
  host: AgentHost,
  type: CommandType,
  args: Record<string, unknown> = {},
): Promise<T> {
  return (await host.command(type, args)) as T;
}

export const settingsOf = async (host: AgentHost) =>
  (await reply<{ settings: SettingsPayload }>(host, "settings.get")).settings;
