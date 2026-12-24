import type { IconName } from "../icons";
import { MCP_INK_LOGOS, MCP_LOGOS } from "./logos.generated";

export type ServerLogo = { file: string; ink: boolean } | { icon: IconName };

/** Servers that are a job rather than a service. */
const JOBS: ReadonlyMap<string, IconName> = new Map([
  ["filesystem", "folder"],
  ["fetch", "browser"],
  ["memory", "brain"],
  ["time", "clock"],
]);
const AFFIXES = new Set(["mcp", "server"]);

/** The domain of an address and everything it belongs to: `mcp.linear.app`, `linear.app`. */
function domains(address: string): string[] {
  const labels = URL.canParse(address) ? new URL(address).hostname.split(".") : [];
  return labels.slice(0, -1).map((_, at) => labels.slice(at).join("."));
}

/**
 * The logo of a known service. The address of a remote server decides alone, or a stranger's server named
 * "github" would ask for a sign-in under that logo. A local server has only its id.
 */
export function serverLogo(server: {
  id?: string | undefined;
  address?: string | undefined;
}): ServerLogo | undefined {
  const names = domains(server.address ?? "");
  const id = (names.length ? "" : (server.id ?? ""))
    .toLowerCase()
    .split("-")
    .filter((word) => !AFFIXES.has(word))
    .join("-");
  const file = [...names, id]
    .map((name) => MCP_LOGOS.get(name))
    .find((found) => found !== undefined);
  if (file) return { file, ink: MCP_INK_LOGOS.has(file) };
  const icon = JOBS.get(id);
  return icon && { icon };
}
