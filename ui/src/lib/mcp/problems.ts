import type { McpServerView } from "../../../../shared/mcp";
import { countLabel } from "../format";
import { t } from "../i18n.svelte";

/** The part of a server page a fix button leads to. */
export type Focus = "keys" | "clientId" | "address" | "log" | "details";
export type Fix =
  | { kind: "sign-in" | "cancel" | "retry"; label: string }
  | { kind: "open"; label: string; focus: Focus }
  | { kind: "link"; label: string; url: string };
export interface Status {
  text: string;
  warn: boolean;
  fix?: Fix | undefined;
}

const NODE = { name: "Node.js", url: "https://nodejs.org/en/download" };
const UV = { name: "uv", url: "https://docs.astral.sh/uv/getting-started/installation/" };
const PYTHON = { name: "Python", url: "https://www.python.org/downloads/" };
const BUN = { name: "Bun", url: "https://bun.sh/docs/installation" };
const PROGRAMS: Record<string, { name: string; url: string }> = {
  node: NODE,
  npx: NODE,
  uv: UV,
  uvx: UV,
  python: PYTHON,
  python3: PYTHON,
  bun: BUN,
  bunx: BUN,
  docker: { name: "Docker", url: "https://docs.docker.com/get-started/get-docker/" },
  deno: { name: "Deno", url: "https://docs.deno.com/runtime/getting_started/installation/" },
};

export function program(command: string): { name: string; url?: string } {
  return Object.hasOwn(PROGRAMS, command)
    ? (PROGRAMS[command] as { name: string; url: string })
    : { name: command };
}

export function toolCount(server: McpServerView): number {
  return server.tools.filter((tool) => !tool.appOnly).length;
}

function problemStatus(server: McpServerView): Status {
  const retry: Fix = { kind: "retry", label: t("Try again") };
  const open = (label: string, focus: Focus): Fix => ({ kind: "open", label, focus });
  const warn = (text: string, fix: Fix): Status => ({ text, warn: true, fix });
  switch (server.problem?.kind) {
    case "sign_in":
      return warn(t("Sign in to use it"), { kind: "sign-in", label: t("Sign in") });
    case "key_rejected":
      return warn(t("The key was not accepted"), open(t("Change key"), "keys"));
    case "client_id":
      return warn(
        t("This service needs an app id from its settings"),
        open(t("Enter id"), "clientId"),
      );
    case "runtime_missing": {
      const missing = program(server.problem.command ?? "");
      return warn(
        t("{0} is not installed", [missing.name]),
        missing.url
          ? { kind: "link", label: t("How to install"), url: missing.url }
          : { kind: "retry", label: t("Check again") },
      );
    }
    case "not_mcp":
      return warn(
        t("There is no MCP server at this address"),
        open(t("Change address"), "address"),
      );
    case "unreachable":
      return warn(t("The server does not answer"), retry);
    case "timeout":
      return warn(t("The server took too long to answer"), retry);
    case "exited":
      return warn(t("The program stopped while starting"), open(t("Show log"), "log"));
    default:
      return warn(t("Did not connect"), open(t("Show details"), "details"));
  }
}

function plainStatus(server: McpServerView, waiting: boolean): Status {
  if (waiting)
    return {
      text: t("Finish signing in in the browser"),
      warn: true,
      fix: { kind: "cancel", label: t("Cancel") },
    };
  if (!server.enabled) return { text: t("Off"), warn: false };
  if (server.state === "connecting") return { text: t("Connecting…"), warn: false };
  if (server.state === "degraded") return { text: t("Connection lost, trying again"), warn: true };
  if (server.problem || server.state === "failed") return problemStatus(server);
  if (server.state === "ready") return { text: countLabel(toolCount(server), "tool"), warn: false };
  return { text: t("Not connected"), warn: false };
}

/** One line about a server and, for a problem, the one button that fixes it. */
export function serverStatus(server: McpServerView, waiting: boolean): Status {
  const status = plainStatus(server, waiting);
  if (!server.module) return status;
  // A module's connection is changed with the module, so those fixes lead to the original message.
  const fix: Fix | undefined =
    status.fix?.kind === "open" && status.fix.focus !== "log"
      ? { kind: "open", label: t("Show details"), focus: "details" }
      : status.fix;
  return { ...status, fix, text: `${t("From module {0}", [server.module])} · ${status.text}` };
}
