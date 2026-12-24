import { LINES_GATE_FAILED, type LinesJournalEntry } from "../../../../shared/lines";
import { baseName } from "../agent";
import { t } from "../i18n.svelte";
import { closeNote } from "./api";

export type LinesAct = NonNullable<LinesJournalEntry["act"]>;

const acts: Record<LinesAct, (note: string) => string> = {
  "thread.created": () => t("Added to open work"),
  "thread.updated": () => t("Brought up to date"),
  "thread.done": () => t("Item finished"),
  "thread.cancelled": () => t("Dropped"),
  "thread.handed": (line) => t("Handed over to {0}", [line]),
  "watch.created": () => t("Now watching"),
  "watch.updated": () => t("Watch changed"),
  "watch.deleted": () => t("No longer watching"),
  "watch.paused": () => t("Watching paused"),
  "watch.resumed": () => t("Watching again"),
  "watch.expired": () => t("Paused after 14 days without news"),
  "task.approved": () => t("Allowed a step in the task"),
  "task.finished": () => t("Task finished"),
  "task.failed": () => t("Task failed"),
  "task.interrupted": () => t("Task stopped"),
  "task.asked": () => t("Task is waiting for an answer"),
  "sandbox.applied": () => t("Changes added to the project"),
  "desktop.asked": () => t("Asked Flamewake to do this on your screen"),
  "person.allowed": () => t("You allowed this"),
  "person.denied": () => t("You did not allow this"),
  "person.answered": () => t("You answered"),
  "person.done": () => t("You marked it finished"),
  "person.cancelled": () => t("You dropped it"),
  undone: () => t("Undone"),
};

function kindTitle(entry: LinesJournalEntry) {
  switch (entry.kind) {
    case "message":
      return t("Your message");
    case "digest":
      return t("Digest");
    case "reconcile":
      return t("Evening look back");
    case "stale":
      return t("Old open work");
    case "first_run":
      return t("First look at your projects");
    case "snooze":
      return t("Reminder");
    case "incident":
      return t("Something went wrong");
    // A task's source is "<project path>: <title>".
    case "task":
      return baseName(entry.source);
    default:
      return entry.source;
  }
}

function waiting(reason: string) {
  switch (reason) {
    case "away":
      return t("waits until you are back");
    case "quiet_hours":
      return t("waits for the end of quiet hours");
    case "initiative_off":
      return t("waits for the digest");
    case "paused":
      return t("paused");
    default:
      return "";
  }
}

function outcome(entry: LinesJournalEntry) {
  if (entry.kind === "action") return t("Something changed");
  switch (entry.decision) {
    case "spoke":
      return t("Told you");
    case "held": {
      const why = waiting(entry.reason);
      return why ? t("{0}: {1}", [t("Not told yet"), why]) : t("Not told yet");
    }
    case "silent":
      return entry.kind === "watch" ? t("Checked, nothing new") : t("Nothing worth telling");
    case "skipped":
      return entry.reason === "paused" ? t("Skipped while paused") : t("Not worth your time");
    case "failed":
      if (entry.kind === "watch") return t("Could not check");
      return entry.kind === "message" ? t("Could not answer") : t("Did not finish");
    case "woke":
      return t("Looking into it");
  }
}

/** What a journal entry says to the person. `reason` is a code and is never shown. */
export function story(entry: LinesJournalEntry): { title: string; what: string; note?: string } {
  const { act } = entry;
  let title = entry.title ?? (act ? entry.source : kindTitle(entry));
  let what: string;
  let note: string | undefined;
  if (act) {
    if (act === "desktop.asked") title = t("Flamewake");
    what = acts[act](entry.note ?? "");
    if (entry.decision === "held") what = `${what} · ${waiting(entry.reason) || t("Not told yet")}`;
    // Closing without a reason records a stock note that only repeats the act.
    if (
      act !== "thread.handed" &&
      entry.note !== closeNote.done &&
      entry.note !== closeNote.cancelled
    )
      note = entry.note;
  } else {
    what = outcome(entry);
    if (
      entry.decision === "skipped" &&
      entry.reason !== "paused" &&
      entry.gateReason !== LINES_GATE_FAILED
    )
      note = entry.gateReason;
  }
  if (entry.project) what = `${baseName(entry.project)} · ${what}`;
  return { title, what, ...(note ? { note } : {}) };
}
