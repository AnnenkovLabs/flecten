import { HOLD_ALLOWANCE_MS } from "../../browser/guard";
import { hostOfUrl } from "../../browser/logins/sites";
import type { BrowserService } from "../../browser/service";
import type { ToolResult } from "../../core/types";
import type { Tool } from "../types";
import { resolveToolPath } from "../util/paths";
import { commonTools } from "./common";
import { devtoolsTools } from "./devtools";
import { extensionTools } from "./extensions";
import { historyTools } from "./history";
import { browserOpenTool } from "./open";
import { browserFolder, toolResult, withPicture } from "./result";

/** Every browser tool of one runtime, each behind the same guard. */

/** A tool without a deadline of its own gets the run's usual one. */
const USUAL_MS = 150_000;

function guarded(service: BrowserService, tool: Tool): Tool {
  return {
    ...tool,
    // A call may first wait for the person to give control back.
    timeoutMs: (args, context) => (tool.timeoutMs?.(args, context) ?? USUAL_MS) + HOLD_ALLOWANCE_MS,
    execute: (args, context) => {
      // Without a way to hand the picture over, the words and the marked elements still arrive.
      const show = async (result: ToolResult, bytes: Uint8Array) =>
        context.inspectImage || context.saveMedia ? withPicture(result, bytes, context) : result;
      const saveTo = (args as { saveTo?: unknown }).saveTo;
      return service.guarded(
        {
          sessionId: context.sessionId,
          tool: tool.name,
          args,
          signal: context.signal,
          alive: () => context.reportProgress?.(),
          folder: browserFolder(context),
          show,
          ...(typeof saveTo === "string" ? { saveTo: resolveToolPath(context.cwd, saveTo) } : {}),
        },
        // Placeholders of the person's values become the values only now, on the way to the page.
        async () => {
          const url = service.session(context.sessionId)?.active()?.url ?? "";
          const filled = await service.privacy.fill(args, { host: hostOfUrl(url) });
          return tool.execute(filled, context);
        },
      );
    },
  };
}

export function browserTools(service: BrowserService): Tool[] {
  const common = [
    ...commonTools(service),
    ...extensionTools({
      extensions: service.extensions,
      mode: (id) => {
        const session = service.session(id);
        return session?.status === "open" ? session.mode : undefined;
      },
      openPage: async (sessionId, url, signal) =>
        toolResult(await service.call(sessionId, "tabs", { operation: "new", url }, signal)),
    }),
    ...historyTools({ history: service.history }),
  ];
  const devtools = devtoolsTools({ tab: (id) => service.tab(id) });
  const open = browserOpenTool(service, { browse: common, devtools: [...common, ...devtools] });
  return [open, ...common, ...devtools].map((tool) => guarded(service, tool));
}
