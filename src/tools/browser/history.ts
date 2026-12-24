import { z } from "zod";
import description from "../../../prompts/tool-description-browser-history.md" with {
  type: "text",
};
import type { Visit } from "../../../shared/browser-library";
import type { History } from "../../browser/history";
import { defineTool, type Tool } from "../types";

export interface HistoryToolHost {
  history: History;
}

const LINES = 30;

const two = (value: number) => String(value).padStart(2, "0");

/** Local time to the minute. */
function when(at: number): string {
  const date = new Date(at);
  return `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())} ${two(date.getHours())}:${two(date.getMinutes())}`;
}

const site = (url: string) => new URL(url).host || "files";

/** Newest first, grouped by site, each address once. */
export function historyText(visits: readonly Visit[]): string {
  const sites = new Map<string, Map<string, { visit: Visit; count: number }>>();
  for (const visit of visits) {
    const pages = sites.get(site(visit.url)) ?? new Map();
    sites.set(site(visit.url), pages);
    const seen = pages.get(visit.url);
    if (seen) seen.count += 1;
    else pages.set(visit.url, { visit, count: 1 });
  }
  const lines: string[] = [];
  let shown = 0;
  for (const [name, pages] of sites) {
    // A heading alone tells nothing, and the last line is kept for what was left out.
    if (lines.length + 2 >= LINES) break;
    lines.push(name);
    for (const { visit, count } of pages.values()) {
      if (lines.length + 1 >= LINES) break;
      const title = visit.title.replaceAll("\n", " ").slice(0, 80);
      lines.push(
        `  ${when(visit.at)} ${visit.by}${count > 1 ? ` x${count}` : ""}  ${title}  ${visit.url.slice(0, 200)}`,
      );
      shown += count;
    }
  }
  if (shown < visits.length)
    lines.push(`${visits.length - shown} more visits not shown. Narrow with find or days.`);
  return lines.join("\n");
}

export function historyTools(host: HistoryToolHost): Tool[] {
  return [
    defineTool({
      name: "browser_history",
      description,
      schema: z
        .object({
          find: z.string().min(1).max(200).optional().describe("Words of the title or address."),
          days: z.number().int().min(1).max(3_650).optional().describe("Only the last days."),
        })
        .strict(),
      group: "browser",
      opensWith: "browser_open",
      permission: () => null,
      provenance: () => ({ source: "web", ref: "browser history" }),
      async execute(query) {
        const visits = await host.history.list(query);
        return {
          ok: true,
          output: visits.length
            ? historyText(visits)
            : "No visited page matches in the browser's history.",
        };
      },
    }),
  ];
}
