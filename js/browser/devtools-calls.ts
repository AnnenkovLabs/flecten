import { join } from "node:path";
import { type AUDIT_CATEGORIES, audit } from "./devtools/audit";
import { consoleDetail, listConsole } from "./devtools/console";
import { emulate } from "./devtools/emulate";
import { clip, markdownCode, pageFunction } from "./devtools/format";
import type { TabLogs } from "./devtools/logs";
import { compareHeap, retainers, summarizeHeap, takeSnapshot } from "./devtools/memory";
import { addMock, listMocks, removeMocks } from "./devtools/mock";
import { listNetwork, networkDetail, responseBody } from "./devtools/network";
import {
  lastReport,
  type PerformanceHost,
  recordLoad,
  startRecording,
  stopRecording,
} from "./devtools/performance";
import { INSIGHTS, insight } from "./devtools/report";
import { styles } from "./devtools/styles";
import type { BrowserTab } from "./types";

/** What the tools of devtools mode do on a tab. The core has checked the arguments. */

export type DevtoolsTab = BrowserTab & TabLogs;

export interface DevtoolsCall {
  signal: AbortSignal;
  /** Where whole results, traces and heap snapshots go. It exists. */
  folder: string;
}

/** Text for the model, or bytes that the core saves to a file. */
type Outcome = string | Buffer;

const VALUE = 8_000;

const AsyncFunction = (async () => {}).constructor as new (body: string) => unknown;

/** `code` as an expression when it reads as one, else as a function body. Only parses. */
function functionBody(code: string): string {
  const expression = `return (\n${code}\n)`;
  try {
    new AsyncFunction(expression);
    return expression;
  } catch {
    new AsyncFunction(code); // A syntax error reaches the model from here.
    return code;
  }
}

/** Runs the code in the page and returns its value as readable JSON. */
const wrap = (body: string) => `async (args) => {
  const run = async () => {
${body}
  };
  const value = await run();
  const seen = new WeakSet();
  const json = JSON.stringify(value, (key, item) => {
    if (typeof item === "function") return "[function " + (item.name || "anonymous") + "]";
    if (typeof item === "bigint") return item + "n";
    if (item instanceof Node) {
      const id = item.id ? "#" + item.id : "";
      return "<" + item.nodeName.toLowerCase() + id + (item.isConnected ? "" : " detached") + ">";
    }
    if (item instanceof Error) return item.stack || item.message;
    if (item instanceof Map) return Object.fromEntries(item);
    if (item instanceof Set) return [...item];
    if (item && typeof item === "object") {
      if (seen.has(item)) return "[already shown]";
      seen.add(item);
    }
    return item;
  }, 2);
  return json === undefined ? String(value) : json;
}`;

/** The element behind a ref of the last outline. */
async function element(tab: DevtoolsTab, ref: string) {
  try {
    const handle = await tab.locator(ref).elementHandle({ timeout: 2_000 });
    if (handle) return handle;
  } catch {
    // Reported below with what to do next.
  }
  throw new Error(`No element has ref ${ref} now. Call browser_look for the current refs.`);
}

async function script(
  tab: DevtoolsTab,
  { code, refs = [] }: { code: string; refs?: string[] },
  { signal, folder }: DevtoolsCall,
): Promise<Outcome> {
  const source = wrap(functionBody(code));
  const handles = await Promise.all(refs.map((ref) => element(tab, ref)));
  const frame = (await handles[0]?.ownerFrame()) ?? tab.page.mainFrame();
  // A script that never returns would hold the page; Chrome can cut it off.
  const terminate = () => {
    void tab
      .cdp()
      .then((cdp) => cdp.send("Runtime.terminateExecution"))
      .catch(() => {});
  };
  signal.addEventListener("abort", terminate, { once: true });
  try {
    const value = (await frame.evaluate(pageFunction(source), handles)) as string;
    if (value.length <= VALUE) return `Returned:\n${markdownCode(value, "json")}`;
    const path = join(folder, `script-${Date.now()}.json`);
    await Bun.write(path, value);
    return `Returned ${value.length} characters, the whole value is in ${path}. The start:\n${markdownCode(value.slice(0, VALUE), "json")}`;
  } finally {
    signal.removeEventListener("abort", terminate);
  }
}

async function network(
  tab: DevtoolsTab,
  { id, body, ...query }: { id?: number; body?: boolean } & Parameters<typeof listNetwork>[1],
  { folder }: DevtoolsCall,
): Promise<Outcome> {
  if (body) {
    if (id === undefined) throw new Error("saveTo needs the id of a request.");
    return responseBody(tab.network, id);
  }
  return id === undefined
    ? listNetwork(tab.network, query)
    : clip(await networkDetail(tab.network, id, folder), 14_000);
}

type Mock = Partial<Parameters<typeof addMock>[1]> & { operation: string; id?: number };

function mock(tab: DevtoolsTab, { operation, id, match, ...rule }: Mock) {
  if (operation === "list") return listMocks(tab.page);
  if (operation === "remove") return removeMocks(tab.page, id);
  if (!match) throw new Error('operation "add" needs match, such as **/api/user*.');
  return addMock(tab.page, { match, ...rule });
}

type Change = Parameters<typeof emulate>[2];

async function emulated(tab: DevtoolsTab, change: Change): Promise<Outcome> {
  if ((change.latitude === undefined) !== (change.longitude === undefined))
    throw new Error("Give latitude and longitude together.");
  return emulate(tab.page, await tab.cdp(), change);
}

type Recording = { operation: string; name?: (typeof INSIGHTS)[number] };

async function performance(
  tab: DevtoolsTab,
  { operation, name }: Recording,
  { signal, folder }: DevtoolsCall,
): Promise<Outcome> {
  if (operation === "insight") {
    if (!name) throw new Error(`insight needs name: ${INSIGHTS.join(", ")}.`);
    return insight(lastReport(tab.page), name);
  }
  const { page, network } = tab;
  const host: PerformanceHost = { page, cdp: await tab.cdp(), network, dir: folder };
  if (operation === "load") return recordLoad(host, signal);
  return operation === "start" ? startRecording(host) : stopRecording(host);
}

interface Heap {
  operation: string;
  snapshot?: number;
  base?: number;
  id?: number;
  class?: string;
  find?: string;
}

async function memory(tab: DevtoolsTab, args: Heap, { folder }: DevtoolsCall): Promise<Outcome> {
  const { operation, snapshot, base, id, find } = args;
  if (operation === "snapshot") return takeSnapshot(tab.page, await tab.cdp(), folder);
  if (operation === "summary") return summarizeHeap(tab.page, snapshot, find);
  if (operation === "compare") return compareHeap(tab.page, base, snapshot);
  if (id === undefined && !args.class) throw new Error("retainers needs id or class.");
  return retainers(tab.page, { id, className: args.class, number: snapshot });
}

type StyleQuery = { ref: string } & Parameters<typeof styles>[3];

/** Arguments of each tool, as its schema in `schemas/tools` describes them. */
export interface DevtoolsArgs {
  script: Parameters<typeof script>[1];
  console: { id?: number } & Parameters<typeof listConsole>[2];
  /** `body` gives the bytes of the response instead of a report. */
  network: Parameters<typeof network>[1];
  mock: Mock;
  emulate: Change;
  styles: StyleQuery;
  performance: Recording;
  memory: Heap;
  audit: { only?: (typeof AUDIT_CATEGORIES)[number] };
}
export type DevtoolsName = keyof DevtoolsArgs;

const TOOLS: {
  [Name in DevtoolsName]: (
    tab: DevtoolsTab,
    args: DevtoolsArgs[Name],
    call: DevtoolsCall,
  ) => Outcome | Promise<Outcome>;
} = {
  script,
  console: (tab, { id, ...query }) =>
    id === undefined
      ? listConsole(tab.page, tab.console, query)
      : consoleDetail(tab.page, tab.console, id),
  network,
  mock,
  emulate: emulated,
  styles: async (tab, { ref, ...query }) =>
    styles(tab.page, await tab.cdp(), await element(tab, ref), query),
  performance,
  memory,
  audit: (tab, { only }, { signal }) => audit(tab.page, tab.console, signal, only),
};

/** Playwright adds a log of what it did, which can hold what was typed. */
const reason = (error: unknown): string =>
  (error instanceof Error ? error.message : String(error)).split("\nCall log:")[0] ?? "";

export async function devtoolsCall<Name extends DevtoolsName>(
  tab: DevtoolsTab,
  name: Name,
  args: DevtoolsArgs[Name],
  call: DevtoolsCall,
): Promise<{ url: string; text: string } | { url: string; body: string }> {
  try {
    const outcome = await TOOLS[name](tab, args, call);
    const url = tab.page.url();
    if (typeof outcome === "string") return { url, text: outcome };
    return { url, body: outcome.toString("base64") };
  } catch (error) {
    throw new Error(reason(error));
  }
}
