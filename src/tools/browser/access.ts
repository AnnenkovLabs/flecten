import { fileURLToPath, pathToFileURL } from "node:url";
import type { ToolContext } from "../types";
import { isInside, resolveToolPath } from "../util/paths";
import { canReadSearchPath } from "../util/read-permission";
import { checkNetworkAllowed } from "../web/search-http";

/** What the browser may load and upload: the same checks as `read` and `web_fetch`. */

/** A file may go to a page only where reading it needs no question. */
export async function readableFile(path: string, context: ToolContext): Promise<string> {
  const resolved = resolveToolPath(context.cwd, path);
  const decision = context.permissions?.check({
    action: "read",
    tool: "read",
    path: resolved,
    cwd: context.cwd,
    sessionId: context.approvalSessionId ?? context.sessionId,
    safety: isInside(context.cwd, resolved, context.authorizedExternalPaths)
      ? "bounded"
      : "unbounded",
  });
  const asks = decision !== undefined && decision.policy !== "allow";
  if (asks || !(await canReadSearchPath(context, resolved, "read")))
    throw new Error(
      `The browser may not read ${resolved}. Copy what is needed into the project and use that file.`,
    );
  return resolved;
}

/**
 * The address to open, or an error that says why not. A bare host gets a scheme, and a path
 * belongs to the site of `page`.
 */
export async function openableUrl(
  input: string,
  context: ToolContext,
  page?: string,
): Promise<string> {
  const given = input.trim();
  const text =
    given.startsWith("/") && page?.startsWith("http") ? new URL(given, page).href : given;
  if (text === "about:blank") return text;
  const local = ["localhost", "127.0.0.1", "[::1]"].some((host) => text.startsWith(host));
  const full = text.includes("://") ? text : `${local ? "http" : "https"}://${text}`;
  let url: URL;
  try {
    url = new URL(full);
  } catch {
    throw new Error(`Not an address: ${input}`);
  }
  if (url.protocol === "file:")
    return pathToFileURL(await readableFile(fileURLToPath(url), context)).href;
  const refused = checkNetworkAllowed(url.href, context);
  if (refused) throw new Error(refused);
  return url.href;
}
