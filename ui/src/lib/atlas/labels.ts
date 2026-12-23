import type { AtlasUnfinished } from "../../../../shared/atlas";
import { LINES_ATLAS_FOLDER } from "../../../../shared/lines";
import { i18n, t } from "../i18n.svelte";
import type { IconName } from "../types";
import type { AtlasSpace } from "./api";
import type { AtlasStore } from "./store.svelte";
import { type AtlasNode, keyOf, trail, UNTITLED } from "./tree";

export const titleOf = (title: string) => (title === UNTITLED ? t("Untitled") : title);

export function iconOf(entry: { kind: AtlasNode["kind"]; type?: string | undefined }): IconName {
  if (entry.kind === "board") return "kanban";
  if (entry.kind === "canvas") return "layers";
  if (entry.kind === "folder") return "folder";
  return entry.type === "milestone" ? "star" : "file";
}

/** The pages edited last. The teammate's own memory pages are not what the person was working on. */
export function recentPages(pages: AtlasStore["pages"], count: number) {
  return pages
    .filter((p) => p.space !== "personal" || !p.path.startsWith(`${LINES_ATLAS_FOLDER}/`))
    .toSorted((a, b) => (b.updated ?? "").localeCompare(a.updated ?? ""))
    .slice(0, count);
}

/** Where something sits, as far as the reader does not already know it: a foreign space and the page above. */
export function where(atlas: AtlasStore, space: AtlasSpace, path: string) {
  const parent = trail(atlas.forest[space] ?? [], keyOf(path)).at(-2);
  const foreign = space === atlas.spaces[0] ? "" : atlas.name(space);
  return [foreign, parent ? titleOf(parent.title) : ""].filter(Boolean).join(" / ");
}

/** A due date as a person reads it; one written by hand in another form stays as it is. */
export function dateLabel(due: string) {
  const day = new Date(`${due}T00:00:00`);
  if (Number.isNaN(day.getTime())) return due;
  return day.toLocaleDateString(i18n.locale, { day: "numeric", month: "long", year: "numeric" });
}

/** Whole days from today to a due date; nothing when it was written by hand in another form. */
export function daysUntil(due: string) {
  const day = new Date(`${due}T00:00:00`).getTime();
  if (Number.isNaN(day)) return;
  return Math.round((day - new Date().setHours(0, 0, 0, 0)) / 86_400_000);
}

/** A due date as a distance: "in 18 days", "yesterday". */
export function dueDistance(due: string) {
  const days = daysUntil(due);
  if (days === undefined) return due;
  return new Intl.RelativeTimeFormat(i18n.locale, { numeric: "auto" }).format(days, "day");
}

const COLUMN_COLORS = new Map([
  ["backlog", "var(--muted)"],
  ["active", "var(--warning)"],
  ["review", "var(--flame-need)"],
  ["done", "var(--atlas)"],
]);
/** A board column by what it means, and by its position when it has no meaning. */
export const columnColor = (role: string, index: number) =>
  COLUMN_COLORS.get(role) ?? `var(--subagent-${index % 6}-body)`;

/** Page statuses are free text; these are the ones the boards give a meaning to. */
export const PAGE_STATUSES = ["backlog", "active", "review", "done"];
export function statusLabel(status: string) {
  return (
    new Map([
      ["backlog", t("Backlog")],
      ["active", t("In Progress")],
      ["review", t("Review")],
      ["done", t("Done")],
    ]).get(status) ?? status
  );
}

export function stateLabel(state: AtlasUnfinished["state"]) {
  return {
    running: t("Running"),
    interrupted: t("Interrupted"),
    waiting: t("Waiting for you"),
    stopped: t("Stopped"),
    unapplied: t("Not applied"),
  }[state];
}
