import type { MessageKey } from "../i18n/catalogs";
import { t } from "../i18n.svelte";

/** Words for a step of the agent: without a subject, and naming it. */
const STEPS: Record<string, [MessageKey, MessageKey?]> = {
  click: ["Clicks the page", "Clicks {0}"],
  point: ["Clicks the page"],
  fill: ["Types text", "Types in {0}"],
  type: ["Types text"],
  press: ["Presses a key", "Presses {0}"],
  select: ["Chooses an option", "Chooses in {0}"],
  check: ["Ticks a box", "Ticks {0}"],
  hover: ["Points at the page", "Points at {0}"],
  drag: ["Drags on the page", "Drags {0}"],
  scroll: ["Scrolls the page"],
  upload: ["Uploads a file"],
  wait: ["Waits for the page"],
  dialog: ["Answers a dialog"],
  handoff: ["Waits for you"],
  go: ["Opens a page", "Opens {0}"],
  open: ["Opens a page", "Opens {0}"],
  look: ["Looks at the page"],
  read: ["Reads the page"],
  shot: ["Takes a picture of the page"],
  login: ["Signs in"],
  script: ["Runs a script on the page"],
};

export function stepText(step: { do: string; subject?: string | undefined }): string {
  const [plain, named] = (Object.hasOwn(STEPS, step.do) && STEPS[step.do]) || ["Works on the page"];
  return named && step.subject ? t(named, [step.subject]) : t(plain);
}
