import type { AtlasUnfinished } from "../../../../shared/atlas";
import { t } from "../i18n.svelte";
import type { TaskStatusKind } from "../types";
import type { NewKind, Section } from "./store.svelte";

export function spaceLabel(space: "project" | "personal" | "server") {
  return space === "project" ? t("Project") : space === "server" ? t("Server") : t("Personal");
}

export function label(kind: NewKind | Section | "note" | "folder") {
  return {
    page: t("Page"),
    spec: t("Spec"),
    plan: t("Plan"),
    milestone: t("Milestone"),
    board: t("Board"),
    canvas: t("Canvas"),
    pages: t("Pages"),
    boards: t("Boards"),
    roadmap: t("Roadmap"),
    unfinished: t("Unfinished"),
    memory: t("Memory"),
    note: t("Note"),
    folder: t("Folder"),
  }[kind];
}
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
/** A project may introduce its own memory categories; those are shown as written. */
export function kindLabel(kind: string) {
  return (
    new Map([
      ["preference", t("Preference")],
      ["lesson", t("Lesson")],
      ["decision", t("Decision")],
      ["commitment", t("Commitment")],
      ["context", t("Context")],
      ["procedure", t("Procedure")],
    ]).get(kind) ?? kind
  );
}
export function stateLabel(state: TaskStatusKind | AtlasUnfinished["state"]) {
  return {
    working: t("Running"),
    running: t("Running"),
    review: t("Review"),
    done: t("Done"),
    error: t("Error"),
    interrupted: t("Interrupted"),
    waiting: t("Waiting for you"),
    stopped: t("Stopped"),
    unapplied: t("Not applied"),
  }[state];
}
