import type { Page } from "playwright-core";
import { z } from "zod";
import type { TabLog } from "../types";
import auditPage from "./audit-page.js" with { type: "text" };
import { oneLine, pageCall, plural } from "./format";
import { type ConsoleDetail, current } from "./logs";

export const AUDIT_CATEGORIES = ["accessibility", "seo", "practices"] as const;
export type AuditCategory = (typeof AUDIT_CATEGORIES)[number];

const LINKS = 30;

/** In order of weight: category, what is wrong, the fix in one line. */
const RULES: Record<string, [AuditCategory, string, string]> = {
  "control-name": ["accessibility", "controls without a name", "add text or aria-label"],
  "field-label": ["accessibility", "fields without a label", "add <label for> or aria-label"],
  contrast: ["accessibility", "text below AA contrast", "darken the text or change the background"],
  "image-alt": ["accessibility", "images without alt", 'add alt, or alt="" for decoration'],
  "hidden-focus": [
    "accessibility",
    "invisible controls still focusable",
    "add inert or tabindex=-1",
  ],
  "duplicate-id": ["accessibility", "duplicate ids", "make each id unique"],
  "target-size": ["accessibility", "targets under 24px", "give at least 24x24px"],
  "heading-order": ["accessibility", "skipped heading levels", "use the next level down"],
  landmarks: ["accessibility", "no main landmark", "wrap the content in <main>"],
  lang: ["accessibility", "no page language", "set <html lang>"],
  title: ["seo", "no title", "add <title>"],
  description: ["seo", "no description", "add <meta name=description>"],
  viewport: ["seo", "no viewport", 'add <meta name=viewport content="width=device-width">'],
  "broken-link": ["seo", "broken links", "fix or remove the address"],
  "console-error": ["practices", "console errors", "see browser_console"],
  "mixed-content": ["practices", "http resources on an https page", "load them over https"],
  "deprecated-api": ["practices", "deprecated APIs", "replace them as the message says"],
};

const PageResult = z.object({
  found: z.array(z.object({ rule: z.string(), where: z.string(), note: z.string() })),
  links: z.array(z.string()),
});

async function brokenLinks(page: Page, links: string[], signal: AbortSignal) {
  const results = await Promise.all(
    links.slice(0, LINKS).map(async (link) => {
      signal.throwIfAborted();
      try {
        const request = page.context().request;
        let status = (await request.head(link, { timeout: 5_000 })).status();
        // Some servers answer HEAD with "method not allowed".
        if (status === 405 || status === 501)
          status = (await request.get(link, { timeout: 5_000 })).status();
        return status >= 400
          ? { rule: "broken-link", where: link, note: String(status) }
          : undefined;
      } catch {
        return { rule: "broken-link", where: link, note: "no answer" };
      }
    }),
  );
  return results.filter((item) => item !== undefined);
}

export async function audit(
  page: Page,
  log: TabLog<ConsoleDetail>,
  signal: AbortSignal,
  only?: AuditCategory,
): Promise<string> {
  const { found, links } = PageResult.parse(await page.evaluate(pageCall(auditPage, null)));
  if (!only || only === "seo") found.push(...(await brokenLinks(page, links, signal)));
  for (const entry of current(log))
    if (entry.kind === "error")
      found.push({ rule: "console-error", where: `#${entry.id}`, note: oneLine(entry.text, 100) });
  const problems = found.filter((item) => !only || RULES[item.rule]?.[0] === only);
  const groups = Object.entries(RULES).flatMap(([rule, [category, title, fix]]) => {
    const hits = problems.filter((item) => item.rule === rule);
    return hits.length ? [{ category, title, fix, hits }] : [];
  });
  const scope = only ? `${only} audit` : "Audit";
  if (!groups.length) return `${scope} of ${page.url()}: no problems found by these checks.`;
  return [
    `${scope} of ${page.url()}: ${plural(problems.length, "problem")} in ${plural(groups.length, "rule")}.`,
    ...groups.flatMap(({ category, title, fix, hits }) => [
      `${title}: ${hits.length} [${category}]. Fix: ${fix}.`,
      ...hits
        .slice(0, 3)
        .map((hit) => [hit.where, hit.note].filter(Boolean).join(": "))
        .filter(Boolean)
        .map((place) => `    ${place}`),
    ]),
  ].join("\n");
}
