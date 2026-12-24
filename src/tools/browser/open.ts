import { z } from "zod";
import browseGuide from "../../../prompts/browser/browse.md" with { type: "text" };
import devtoolsGuide from "../../../prompts/browser/devtools.md" with { type: "text" };
import description from "../../../prompts/tool-description-browser-open.md" with { type: "text" };
import { BrowserModeSchema } from "../../../shared/browser";
import type { BrowserService } from "../../browser/service";
import { wrapUntrusted } from "../../core/loop/tool-message";
import { TOOL_SEARCH } from "../tool-search";
import { defineTool, type Tool } from "../types";
import { openableUrl } from "./access";
import { pageText } from "./page-text";
import { downloadFolder, toolResult } from "./result";

/** Opening a browser loads the tools of its mode and says how to work with them. */

const GUIDES = { browse: browseGuide, devtools: devtoolsGuide };
const TEXT_PART = 6_000;
/** Opening may first download a browser. */
const OPEN_MS = 32 * 60_000;

export function browserOpenTool(
  service: BrowserService,
  /** The tools each mode loads. */
  modes: { browse: readonly Tool[]; devtools: readonly Tool[] },
): Tool {
  return defineTool({
    name: "browser_open",
    description: description.trim(),
    schema: z
      .object({
        mode: BrowserModeSchema.describe(
          "browse: read and use sites. devtools: build and debug pages.",
        ),
        url: z.string().min(1).max(8192).optional().describe("Address to open."),
        extensions: z
          .boolean()
          .optional()
          .describe("false: a clean browser without the person's extensions."),
        profile: z
          .string()
          .min(1)
          .max(40)
          .optional()
          .describe("Name of a profile, to use its sign-ins."),
      })
      .strict(),
    group: "browser",
    timeoutMs: () => OPEN_MS,
    permission: () => "network",
    async execute({ mode, url, extensions, profile }, context) {
      const target = url ? await openableUrl(url, context) : undefined;
      const options = { folder: await downloadFolder(context) };
      const { sessionId, signal } = context;
      const args = { mode, ...(target ? { url: target } : {}), extensions, profile };
      const opened = await service.call(sessionId, "open", args, signal, options);
      const shows = mode === "browse" ? "read" : "look";
      const page = await service.call(sessionId, shows, {}, signal, options);
      const text =
        mode === "browse" ? `${page.text}\n\n${pageText(page, { part: TEXT_PART })}` : page.text;
      const tools = modes[mode];
      const values = await service.privacy.names();
      const notes = [
        ...(service.firstOpen(sessionId, mode) ? [GUIDES[mode].trim()] : []),
        `Tools of ${mode} mode: ${tools.map((tool) => tool.name).join(", ")}.`,
        ...(values.length
          ? [`Values of the person you can type without seeing them: ${values.join(" ")}`]
          : []),
        ...opened.notes,
        ...page.notes,
        ...(opened.error ? [opened.error] : []),
      ];
      const provenance = { source: "web" as const, ref: page.url };
      return {
        ...toolResult({ ...page, ok: true, notes }, text),
        data: {
          kind: TOOL_SEARCH,
          loaded: tools.map((tool) => tool.name),
          // Where the protocol expands the loaded tools itself, this is the page it reads.
          note: wrapUntrusted(text, provenance),
        },
      };
    },
  });
}
