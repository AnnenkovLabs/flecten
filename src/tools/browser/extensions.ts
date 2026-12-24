import { z } from "zod";
import description from "../../../prompts/tool-description-browser-extensions.md" with {
  type: "text",
};
import type { BrowserMode } from "../../../shared/browser";
import type { BrowserExtension, ExtensionBuild } from "../../../shared/browser-library";
import type { Extensions, Installed, Prepared } from "../../browser/extensions";
import { permissionWords } from "../../browser/extensions/permissions";
import { parseSource } from "../../browser/extensions/sources";
import { BROWSER, failure, otherMode } from "../../browser/extensions/stage";
import type { ToolResult } from "../../core/types";
import { defineTool, type Tool, type ToolContext } from "../types";
import { readableFile } from "./access";
import { approve } from "./approve";

export interface ExtensionToolHost {
  extensions: Extensions;
  /** Mode of the chat's browser, or nothing when none is open. */
  mode(sessionId: string): BrowserMode | undefined;
  /** Opens an address in a new tab of the chat's browser and gives back what it shows. */
  openPage(sessionId: string, url: string, signal: AbortSignal): Promise<ToolResult>;
}

const Args = z
  .object({
    operation: z.enum(["list", "install", "open", "reload", "remove"]),
    from: z
      .string()
      .min(1)
      .max(4_096)
      .optional()
      .describe("With install: Chrome Web Store or addons.mozilla.org address, or a folder."),
    id: z.string().min(1).max(200).optional().describe("With open, reload and remove."),
    page: z.enum(["popup", "options"]).optional().describe("With open; default popup."),
    browsers: z
      .enum(["both", "chrome", "firefox"])
      .optional()
      .describe("With install: which browsers get it; default both."),
    other: z
      .string()
      .min(1)
      .max(4_096)
      .optional()
      .describe('With install: the other browser\'s store address or folder, or "adapt".'),
  })
  .strict();

const MODES = { chrome: ["devtools"], firefox: ["browse"], both: ["devtools", "browse"] } as const;

function buildLine(build: ExtensionBuild): string {
  const pages = [build.hasPopup ? "popup" : "", build.hasOptions ? "options" : ""]
    .filter(Boolean)
    .join(" and ");
  const notes = [
    `${build.mode} mode`,
    ...(build.match === "adapted" ? ["adapted from the other browser"] : []),
    ...(build.pending ? ["waits for the browser to restart"] : []),
    ...(pages ? [`has ${pages}`] : []),
  ].join(", ");
  return `    ${BROWSER[build.mode]} ${build.version} (${notes})${
    build.permissions.length ? ` may: ${permissionWords(build.permissions).join("; ")}` : ""
  }`;
}

const row = (extension: BrowserExtension) =>
  [
    `${extension.id}: ${extension.name} (${extension.enabled ? "on" : "switched off"})`,
    ...extension.builds.map(buildLine),
  ].join("\n");

const asks = (context: ToolContext, label: string, target: string, detail: string) =>
  approve(context, {
    tool: "browser_extensions",
    action: "network",
    target,
    risks: [{ id: "browser-extension", label, detail: detail || "It asks for no permissions." }],
  });

/** What each browser's package may do, named together when they ask for the same. */
function permissionsByBrowser(extension: BrowserExtension): string {
  const lines = extension.builds.map((build) => ({
    name: BROWSER[build.mode],
    words: permissionWords(build.permissions).join("; ") || "no permissions",
  }));
  if (lines.every((line) => line.words === lines[0]?.words))
    return `${lines.map((line) => line.name).join(" and ")}: ${lines[0]?.words}`;
  return lines.map((line) => `${line.name}: ${line.words}`).join(". ");
}

/** A folder is read like any file of the project: relative to it, and only where allowed. */
const located = async (from: string, context: ToolContext) =>
  parseSource(from).kind === "folder" ? readableFile(from.trim(), context) : from;

/** The choices when nothing says for certain what the other browser gets. */
function choices(prepared: Prepared): string {
  const [build] = prepared.extension.builds;
  if (!build) return "";
  const missing = otherMode(build.mode);
  return [
    `Not installed yet: ${prepared.extension.name} has no certain ${BROWSER[missing]} version.`,
    ...prepared.failed.map(failure),
    "Call install again with the same from and one of these:",
    ...prepared.candidates.map(
      (found) =>
        `- other: "${found.from}" (${found.name} by ${found.author}, ${found.users} users)`,
    ),
    ...(build.mode === "browse"
      ? ["- other: the Chrome Web Store address of the same extension, if you know it"]
      : []),
    ...(prepared.adaptable
      ? ['- other: "adapt" (this package with a changed manifest; parts of it may not work)']
      : []),
    `- browsers: "${BROWSER[build.mode].toLowerCase()}" (only ${BROWSER[build.mode]})`,
  ].join("\n");
}

function outcome(installed: Installed): string {
  const builds = installed.builds.map((build) => {
    const how = build.match === "adapted" ? ", adapted so parts of it may not work" : "";
    const when = build.pending ? ", takes effect when that browser starts again" : "";
    return `${BROWSER[build.mode]} ${build.version} (${build.mode} mode${how}${when})`;
  });
  return [
    `${installed.name}, id ${installed.id}: ${builds.join(" and ")}.`,
    ...(installed.failed ?? []).map((lost) => `Not installed. ${failure(lost)}`),
  ].join("\n");
}

async function install(
  host: ExtensionToolHost,
  {
    from,
    browsers = "both",
    other,
  }: { from: string; browsers?: keyof typeof MODES | undefined; other?: string | undefined },
  context: ToolContext,
) {
  const prepared = await host.extensions.prepare(await located(from, context), context.signal, {
    modes: [...MODES[browsers]],
    other: other === undefined || other === "adapt" ? other : await located(other, context),
  });
  try {
    const { extension, candidates, adaptable } = prepared;
    const half = browsers === "both" && other === undefined && extension.builds.length === 1;
    if (half && (candidates.length || adaptable)) return choices(prepared);
    await asks(
      context,
      `Install the extension ${extension.name}`,
      from,
      permissionsByBrowser(extension),
    );
    return `Installed ${outcome(await prepared.commit(true))}`;
  } finally {
    await prepared.discard();
  }
}

async function reload(host: ExtensionToolHost, id: string, context: ToolContext) {
  const known = (await host.extensions.list()).find((extension) => extension.id === id);
  if (known && !known.builds.some((build) => build.source === "folder"))
    throw new Error(`reload is for extensions installed from a folder; ${known.name} is not one.`);
  const prepared = await host.extensions.prepareUpdate(id, context.signal);
  try {
    if (prepared.added.length)
      await asks(
        context,
        `Reload ${prepared.extension.name} with new permissions`,
        id,
        permissionWords(prepared.added).join("; "),
      );
    return `Read again from its folder. ${outcome(await prepared.commit())}\nReload open pages to run its new content scripts.`;
  } finally {
    await prepared.discard();
  }
}

export function extensionTools(host: ExtensionToolHost): Tool[] {
  return [
    defineTool({
      name: "browser_extensions",
      description,
      schema: Args,
      group: "browser",
      opensWith: "browser_open",
      permission: () => "network",
      provenance: () => ({ source: "web", ref: "browser extensions" }),
      timeoutMs: () => 180_000,
      async execute(args, context): Promise<ToolResult> {
        const { operation, from, id, browsers, other, page = "popup" } = args;
        const need = (value: string | undefined, name: string) => {
          if (!value) throw new Error(`operation "${operation}" needs ${name}.`);
          return value;
        };
        try {
          if (operation === "list") {
            const all = await host.extensions.list();
            return {
              ok: true,
              output: all.length ? all.map(row).join("\n") : "No extensions are installed.",
            };
          }
          if (operation === "install")
            return {
              ok: true,
              output: await install(host, { from: need(from, "from"), browsers, other }, context),
            };
          const target = need(id, "id");
          if (operation === "reload")
            return { ok: true, output: await reload(host, target, context) };
          if (operation === "remove") {
            const found = (await host.extensions.list()).find((item) => item.id === target);
            if (!found) throw new Error(`No extension ${target} is installed. List them first.`);
            await asks(
              context,
              `Remove the extension ${found.name}`,
              target,
              permissionsByBrowser(found),
            );
            await host.extensions.remove(target);
            return { ok: true, output: `Removed ${found.name}.` };
          }
          if (host.mode(context.sessionId) !== "devtools")
            throw new Error(
              'Extension pages open only in devtools mode. Call browser_open with mode "devtools" and then open the site there.',
            );
          const url = await host.extensions.pageUrl(target, page);
          const opened = await host.openPage(context.sessionId, url, context.signal);
          // What a popup says about the current tab is about itself, which would mislead.
          return {
            ...opened,
            notice: [
              opened.notice,
              `This ${page} is open as its own tab: what it says about "this tab" or "this site" means itself, not the page you came from.`,
            ]
              .filter(Boolean)
              .join("\n"),
          };
        } catch (error) {
          return { ok: false, output: "", error: (error as Error).message };
        }
      },
    }),
  ];
}
