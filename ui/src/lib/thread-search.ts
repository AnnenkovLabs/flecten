import { i18n } from "./i18n.svelte";
import { toolReferences } from "./markdown/tool-references";
import { messageDisplayText } from "./message-images";
import { buildRunEntries } from "./run/action-groups";
import {
  actionStructuredText,
  formatInputValue,
  markdownPlainText,
  stripHtmlText,
} from "./thread-search-text";
import type { RunAction, ThreadItem } from "./types";

export type ThreadMatchTarget =
  | { area: "item" }
  | { area: "answer-markdown" }
  | { area: "answer-summary" }
  | { area: "run-text" }
  | { area: "run-reasoning"; turnIndex: number }
  | { area: "run-action-head"; actionId: string; groupId?: string }
  | { area: "run-action-detail"; actionId: string; groupId?: string }
  | { area: "run-action-technical"; actionId: string; groupId?: string };

export interface ThreadMatch {
  itemId: string;
  kind: ThreadItem["kind"];
  target: ThreadMatchTarget;
  /** 0-based occurrence index inside this target's rendered text. */
  occurrence: number;
}

export interface RunSearchFocus {
  actionId?: string | undefined;
  groupId?: string | undefined;
  turnIndex?: number | undefined;
  openDetail?: boolean | undefined;
  openTechnical?: boolean | undefined;
}

export interface ThreadSearchOptions {
  matchCase?: boolean;
  tools?: ReadonlyMap<string, RunAction>;
}

export function normalizeSearchQuery(query: string, matchCase: boolean): string {
  if (!query || query.trim().length === 0) return "";
  return matchCase ? query : query.toLocaleLowerCase(i18n.locale);
}

export function countTextOccurrences(text: string, needle: string, matchCase: boolean): number {
  if (!needle || !text) return 0;
  const haystack = matchCase ? text : text.toLocaleLowerCase(i18n.locale);
  let count = 0;
  let cursor = 0;
  let found = haystack.indexOf(needle, cursor);
  while (found >= 0) {
    count += 1;
    cursor = found + needle.length;
    found = haystack.indexOf(needle, cursor);
  }
  return count;
}

function pushMatches(
  out: ThreadMatch[],
  itemId: string,
  kind: ThreadItem["kind"],
  target: ThreadMatchTarget,
  text: string,
  needle: string,
  matchCase: boolean,
): void {
  const count = countTextOccurrences(text, needle, matchCase);
  for (let occurrence = 0; occurrence < count; occurrence += 1) {
    out.push({ itemId, kind, target, occurrence });
  }
}

function pushActionMatches(
  out: ThreadMatch[],
  itemId: string,
  kind: ThreadItem["kind"],
  action: RunAction,
  needle: string,
  matchCase: boolean,
  groupId?: string,
): void {
  const headText = [
    action.subagent?.name ?? action.label,
    action.subagent ? "" : (action.explanation ?? action.subject ?? ""),
  ]
    .filter(Boolean)
    .join(" ");
  pushMatches(
    out,
    itemId,
    kind,
    { area: "run-action-head", actionId: action.id, ...(groupId ? { groupId } : {}) },
    headText,
    needle,
    matchCase,
  );

  const detailText = actionStructuredText(action);
  pushMatches(
    out,
    itemId,
    kind,
    { area: "run-action-detail", actionId: action.id, ...(groupId ? { groupId } : {}) },
    detailText,
    needle,
    matchCase,
  );

  const input = formatInputValue(action.detail?.input);
  const technicalText = [
    action.tool ?? "",
    input,
    action.tool === "task" ? (action.detail?.output ?? "") : "",
  ]
    .filter(Boolean)
    .join("\n");
  pushMatches(
    out,
    itemId,
    kind,
    { area: "run-action-technical", actionId: action.id, ...(groupId ? { groupId } : {}) },
    technicalText,
    needle,
    matchCase,
  );
}

/** Builds occurrence-level search matches across the thread in visual document order. */
export function buildThreadMatches(
  items: readonly ThreadItem[],
  query: string,
  options: ThreadSearchOptions = {},
): ThreadMatch[] {
  const matchCase = options.matchCase === true;
  const needle = normalizeSearchQuery(query, matchCase);
  if (!needle) return [];

  const matches: ThreadMatch[] = [];
  const toolKeys = options.tools ? new Set(options.tools.keys()) : new Set<string>();

  for (const item of items) {
    switch (item.kind) {
      case "message":
        pushMatches(
          matches,
          item.id,
          item.kind,
          { area: "item" },
          messageDisplayText(item.text, item.images),
          needle,
          matchCase,
        );
        break;
      case "error":
        pushMatches(matches, item.id, item.kind, { area: "item" }, item.text, needle, matchCase);
        break;
      case "notice":
        pushMatches(
          matches,
          item.id,
          item.kind,
          { area: "item" },
          [item.text, item.meta ?? ""].filter(Boolean).join("\n"),
          needle,
          matchCase,
        );
        break;
      case "approval":
        pushMatches(
          matches,
          item.id,
          item.kind,
          { area: "item" },
          [item.approval.tool, item.approval.target, item.approval.reason]
            .filter(Boolean)
            .join("\n"),
          needle,
          matchCase,
        );
        break;
      case "worker":
        break;
      case "answer": {
        if (item.text) {
          const parts = toolReferences(item.text, toolKeys);
          let mdText = "";
          for (const part of parts) {
            if (part.kind === "markdown") {
              mdText += `${markdownPlainText(part.text)}\n`;
            } else {
              if (mdText) {
                pushMatches(
                  matches,
                  item.id,
                  item.kind,
                  { area: "answer-markdown" },
                  mdText,
                  needle,
                  matchCase,
                );
                mdText = "";
              }
              const mirrored = options.tools?.get(part.id);
              if (mirrored)
                pushActionMatches(matches, item.id, item.kind, mirrored, needle, matchCase);
            }
          }
          if (mdText) {
            pushMatches(
              matches,
              item.id,
              item.kind,
              { area: "answer-markdown" },
              mdText,
              needle,
              matchCase,
            );
          }
        }
        if (item.summaryHtml) {
          pushMatches(
            matches,
            item.id,
            item.kind,
            { area: "answer-summary" },
            stripHtmlText(item.summaryHtml),
            needle,
            matchCase,
          );
        }
        break;
      }
      case "run": {
        const timeline = buildRunEntries(item.summary.turns, item.summary.list);
        for (const entry of timeline) {
          if (entry.kind === "reasoning") {
            pushMatches(
              matches,
              item.id,
              item.kind,
              { area: "run-reasoning", turnIndex: entry.turn.index },
              markdownPlainText(entry.turn.reasoning),
              needle,
              matchCase,
            );
          } else if (entry.kind === "group") {
            for (const action of entry.actions) {
              pushActionMatches(matches, item.id, item.kind, action, needle, matchCase, entry.id);
            }
          } else {
            pushActionMatches(matches, item.id, item.kind, entry.action, needle, matchCase);
          }
        }
        if (item.summary.text) {
          pushMatches(
            matches,
            item.id,
            item.kind,
            { area: "run-text" },
            item.summary.text,
            needle,
            matchCase,
          );
        }
        break;
      }
    }
  }

  return matches;
}

/** Returns expansion instructions for RunGroup and its children when a match targets inside it. */
export function runSearchFocus(
  match: ThreadMatch | undefined,
  itemId: string,
): RunSearchFocus | undefined {
  if (!match || match.itemId !== itemId) return undefined;
  const { target } = match;
  if (target.area === "run-reasoning") {
    return { turnIndex: target.turnIndex };
  }
  if (target.area === "run-action-head") {
    return { actionId: target.actionId, groupId: target.groupId };
  }
  if (target.area === "run-action-detail") {
    return { actionId: target.actionId, groupId: target.groupId, openDetail: true };
  }
  if (target.area === "run-action-technical") {
    return {
      actionId: target.actionId,
      groupId: target.groupId,
      openDetail: true,
      openTechnical: true,
    };
  }
  return undefined;
}
