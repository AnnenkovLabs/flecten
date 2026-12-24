import { tmpdir } from "node:os";
import { join } from "node:path";
import type { z } from "zod";
import type { TabLogs } from "../../browser/devtools/logs";
import type { BrowserTab } from "../../browser/types";
import type { ToolResult } from "../../core/types";
import type { PermissionAction } from "../../security/types";
import { defineTool, type Tool, type ToolContext } from "../types";
import { prepareScratch } from "../util/scratch";

export type DevtoolsTab = BrowserTab & TabLogs;

export interface DevtoolsHost {
  /** The active tab; throws a clear error when no browser is open in DevTools mode. */
  tab(sessionId: string): Promise<DevtoolsTab>;
}

/** The chat's scratch folder, where whole results, traces and heap snapshots go. */
export async function scratch(context: ToolContext): Promise<string> {
  const path = context.scratchDir ?? join(tmpdir(), "flecten-browser", context.sessionId);
  await prepareScratch(path);
  return path;
}

interface Definition<T> {
  name: string;
  description: string;
  schema: z.ZodType<T>;
  seconds?: number;
  permission?: (args: T) => PermissionAction;
  run(args: T, tab: DevtoolsTab, context: ToolContext): Promise<string | ToolResult>;
}

function reason(error: unknown): string {
  const text = error instanceof Error ? error.message : String(error);
  return text.split("\nCall log:")[0] ?? text;
}

function within<T>(work: Promise<T>, signal: AbortSignal, late: string): Promise<T> {
  return new Promise((resolve, reject) => {
    const stop = () => reject(new Error(late));
    if (signal.aborted) return stop();
    signal.addEventListener("abort", stop, { once: true });
    work.then(resolve, reject).finally(() => signal.removeEventListener("abort", stop));
  });
}

export function devtoolsTool<T>(host: DevtoolsHost, definition: Definition<T>): Tool {
  const { name, description, schema, permission, run, seconds = 30 } = definition;
  return defineTool<T>({
    name,
    description,
    schema,
    group: "browser",
    opensWith: "browser_open",
    timeoutMs: () => (seconds + 5) * 1_000,
    permission: permission ?? (() => "network"),
    provenance: () => ({ source: "web", ref: "browser page" }),
    async execute(args, context) {
      try {
        const tab = await host.tab(context.sessionId);
        const signal = AbortSignal.any([context.signal, AbortSignal.timeout(seconds * 1_000)]);
        const reply = await within(
          run(args, tab, { ...context, signal }),
          signal,
          context.signal.aborted
            ? "Cancelled."
            : `${name} did not finish in ${seconds}s. A dialog may be open on the page: answer it with the dialog step of browser_act, or reload with browser_go.`,
        );
        const result = typeof reply === "string" ? { ok: true, output: reply } : reply;
        return { ...result, provenance: { source: "web", ref: tab.page.url() } };
      } catch (error) {
        return { ok: false, output: "", error: reason(error) };
      }
    },
  });
}

/** The element behind a ref of the last outline. */
export async function element(tab: DevtoolsTab, ref: string) {
  try {
    const handle = await tab.locator(ref).elementHandle({ timeout: 2_000 });
    if (handle) return handle;
  } catch {
    // Reported below with what to do next.
  }
  throw new Error(`No element has ref ${ref} now. Call browser_look for the current refs.`);
}
