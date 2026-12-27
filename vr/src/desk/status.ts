import { t } from "../text";

/** What is going on, as the notebook keeps it: always one plain sentence. */
export interface Situation {
  connection: "connecting" | "online" | "offline" | "unpaired" | "empty";
  listening: boolean;
  waiting: boolean;
  phase: "idle" | "talking" | "working";
  action: string | undefined;
  tests: boolean | undefined;
  /** The result of the last request, until the next one. */
  finished: "done" | "failed" | "stopped" | undefined;
  helpers: number;
  /** A request is waiting for the squats to end. */
  holding: boolean;
}

export const calm = (): Situation => ({
  connection: "connecting",
  listening: false,
  waiting: false,
  phase: "idle",
  action: undefined,
  tests: undefined,
  finished: undefined,
  helpers: 0,
  holding: false,
});

export function stateLine(s: Situation): string {
  if (s.connection === "unpaired") return t("Type the pairing code from your computer");
  if (s.connection === "offline") return t("No connection to your computer. I am trying again.");
  if (s.connection === "connecting") return t("Connecting to your computer.");
  if (s.connection === "empty") return t("Open a project in Flecten on your computer.");
  if (s.listening) return t("I am listening.");
  if (s.waiting) return t("I am waiting for your answer.");
  if (s.holding) return t("Ten squats, then I start.");
  if (s.phase === "working") {
    if (s.action) return s.action;
    if (s.tests !== undefined) return t(s.tests ? "The tests passed." : "The tests failed.");
    if (s.helpers === 1) return t("1 helper is working.");
    if (s.helpers > 1) return t("{count} helpers are working.", { count: s.helpers });
    return t("I am thinking.");
  }
  if (s.phase === "talking") return t("I am answering.");
  if (s.finished === "stopped") return t("I stopped the work.");
  if (s.finished === "failed") return t("I could not finish.");
  if (s.finished === "done") return t("Done.");
  return t("Ready. Tell me what to do.");
}
