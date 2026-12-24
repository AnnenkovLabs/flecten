import { join } from "node:path";
import { z } from "zod";
import consoleDescription from "../../../prompts/tool-description-browser-console.md" with {
  type: "text",
};
import mockDescription from "../../../prompts/tool-description-browser-mock.md" with {
  type: "text",
};
import networkDescription from "../../../prompts/tool-description-browser-network.md" with {
  type: "text",
};
import scriptDescription from "../../../prompts/tool-description-browser-script.md" with {
  type: "text",
};
import { CONSOLE_LEVELS, consoleDetail, listConsole } from "../../browser/devtools/console";
import { bytes, clip, pageFunction } from "../../browser/devtools/format";
import { addMock, listMocks, removeMocks } from "../../browser/devtools/mock";
import {
  listNetwork,
  networkDetail,
  RESOURCE_TYPES,
  responseBody,
} from "../../browser/devtools/network";
import type { ToolResult } from "../../core/types";
import { atomicWrite } from "../../util/atomic";
import { markdownCode } from "../../util/markdown";
import type { Tool, ToolContext } from "../types";
import { mutationPath } from "../util/mutation-path";
import { runWrite } from "../write/run";
import { inspectTools } from "./devtools-inspect";
import {
  type DevtoolsHost,
  type DevtoolsTab,
  devtoolsTool,
  element,
  scratch,
} from "./devtools-tool";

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

async function script(
  { code, refs = [] }: { code: string; refs?: string[] | undefined },
  tab: DevtoolsTab,
  context: ToolContext,
): Promise<string> {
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
  context.signal.addEventListener("abort", terminate, { once: true });
  try {
    const value = (await frame.evaluate(pageFunction(source), handles)) as string;
    if (value.length <= VALUE) return `Returned:\n${markdownCode(value, "json")}`;
    const path = join(await scratch(context), `script-${Date.now()}.json`);
    await Bun.write(path, value);
    return `Returned ${value.length} characters, the whole value is in ${path}. The start:\n${markdownCode(value.slice(0, VALUE), "json")}`;
  } finally {
    context.signal.removeEventListener("abort", terminate);
  }
}

/** Saves a response body under the same checks as the `write` tool. */
async function save(body: Buffer, saveTo: string, context: ToolContext): Promise<ToolResult> {
  const text = body.toString("utf8");
  if (Buffer.from(text, "utf8").equals(body))
    return runWrite({ path: saveTo, content: text }, context);
  const path = await mutationPath(context.cwd, saveTo, undefined, context.authorizedExternalPaths);
  const decision = await context.sandbox?.checkWrite(path);
  if (decision && !decision.allowed) return { ok: false, output: "", error: decision.reason };
  if (await Bun.file(path).exists())
    return { ok: false, output: "", error: `${saveTo} exists. Choose another file name.` };
  await atomicWrite(path, body, undefined, context.signal);
  return { ok: true, output: `Wrote ${saveTo} (${bytes(body.length)}, binary).` };
}

const Id = z.number().int().positive();

export function devtoolsTools(host: DevtoolsHost): Tool[] {
  return [
    devtoolsTool(host, {
      name: "browser_script",
      description: scriptDescription,
      schema: z
        .object({
          code: z
            .string()
            .min(1)
            .max(50_000)
            .describe("An expression, or the body of an async function with return."),
          refs: z
            .array(z.string().min(1).max(40))
            .max(20)
            .optional()
            .describe("Refs of the outline; the elements arrive in args, in this order."),
        })
        .strict(),
      run: script,
    }),
    devtoolsTool(host, {
      name: "browser_console",
      description: consoleDescription,
      schema: z
        .object({
          level: z.enum(CONSOLE_LEVELS).optional().describe("Only this level."),
          find: z.string().max(200).optional().describe("Only messages containing this text."),
          id: Id.optional().describe("One message with arguments and stack."),
          all: z.boolean().optional().describe("Include pages left before the current one."),
        })
        .strict(),
      run: ({ id, ...query }, tab) =>
        id === undefined
          ? listConsole(tab.page, tab.console, query)
          : consoleDetail(tab.page, tab.console, id),
    }),
    devtoolsTool(host, {
      name: "browser_network",
      description: networkDescription,
      permission: (args) => (args.saveTo ? "write" : "network"),
      schema: z
        .object({
          type: z.enum(RESOURCE_TYPES).optional().describe("Only this resource type."),
          find: z.string().max(500).optional().describe("Only method and address containing this."),
          failed: z.boolean().optional().describe("Only failed requests and statuses from 400."),
          all: z.boolean().optional().describe("Include pages left before the current one."),
          id: Id.optional().describe("One request in full."),
          saveTo: z
            .string()
            .min(1)
            .max(1_000)
            .optional()
            .describe("With id: write the response body to this file."),
        })
        .strict(),
      async run({ id, saveTo, ...query }, tab, context) {
        if (saveTo !== undefined) {
          if (id === undefined) throw new Error("saveTo needs the id of a request.");
          return save(await responseBody(tab.network, id), saveTo, context);
        }
        return id === undefined
          ? listNetwork(tab.network, query)
          : clip(await networkDetail(tab.network, id), 14_000);
      },
    }),
    devtoolsTool(host, {
      name: "browser_mock",
      description: mockDescription,
      schema: z
        .object({
          operation: z.enum(["add", "list", "remove"]),
          match: z
            .string()
            .min(1)
            .max(2_000)
            .optional()
            .describe("Address glob such as **/api/user*, needed for add."),
          method: z.string().max(10).optional().describe("Only this method."),
          status: z.number().int().min(100).max(599).optional().describe("Default 200."),
          headers: z.record(z.string(), z.string()).optional().describe("Response headers."),
          body: z.string().max(200_000).optional().describe("Response body."),
          abort: z.boolean().optional().describe("Fail the request as a network error."),
          delayMs: z.number().int().min(0).max(30_000).optional().describe("Answer late."),
          times: z.number().int().positive().optional().describe("Stop after this many hits."),
          id: Id.optional().describe("Mock to remove; without it all are removed."),
        })
        .strict(),
      async run({ operation, id, match, ...rule }, tab) {
        if (operation === "list") return listMocks(tab.page);
        if (operation === "remove") return removeMocks(tab.page, id);
        if (!match) throw new Error('operation "add" needs match, such as **/api/user*.');
        return addMock(tab.page, { match, ...rule });
      },
    }),
    ...inspectTools(host),
  ];
}
