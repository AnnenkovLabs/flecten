import type { TwinDelegateInput, TwinSnapshot } from "../../shared/twin";
import { markdownData } from "../util/markdown";
import { areaIndex } from "./library-view";

const MAX_MESSAGES = 10_000;
const MAX_RULES = 8_000;

function recentMessages(messages: readonly string[], limit: number): string[] {
  const selected: string[] = [];
  let room = limit;
  for (const message of [...messages].reverse()) {
    if (room <= 0) break;
    const kept = message.slice(-room);
    selected.unshift(kept);
    room -= kept.length;
  }
  return selected;
}

/** Rules I stated about everything. They are the only library text that always travels along. */
function everywhere(entries: TwinSnapshot["entries"]): string {
  let room = MAX_RULES;
  const rows: string[] = [];
  for (const { id, area, layer, content, appliesWhen, voice } of entries) {
    if (area || layer !== "rule") continue;
    const row = `- \`${id}\` ${content} (${appliesWhen})${voice ? ` In my words: ${voice}` : ""}`;
    if (row.length > room) continue;
    rows.push(row);
    room -= row.length;
  }
  return rows.join("\n");
}

export interface WakePlaces {
  trajectory?: string | undefined;
  library: string;
  desk: string;
  browser: boolean;
}

/** What Twin is told when it wakes: what changed and where to look, never the work itself. */
export function wakeMessage(
  input: TwinDelegateInput,
  entries: TwinSnapshot["entries"],
  places: WakePlaces,
): string {
  const rules = everywhere(entries);
  return [
    `# Moment: ${input.phase}`,
    "",
    ...(input.directive ? [input.directive, ""] : []),
    `- Trajectory: ${places.trajectory ?? "not available for this chat"}`,
    ...(input.since ? [`- New since you last looked: steps after ${input.since}`] : []),
    `- Library: ${places.library}`,
    `- Desk: ${places.desk}`,
    `- Browser: ${places.browser ? "available" : "not available"}`,
    ...(input.areas?.length
      ? [
          `- Areas so far: ${input.areas.map((area) => [area.type, area.subtype].filter(Boolean).join(" / ")).join(", ")}`,
        ]
      : []),
    "",
    markdownData("Task", [], input.task.slice(0, 12_000)),
    "",
    markdownData(
      "My messages in this chat, oldest first",
      [],
      JSON.stringify(recentMessages(input.userMessages, MAX_MESSAGES)),
    ),
    ...(input.result === undefined
      ? []
      : ["", markdownData("The reply I see in the chat", [], input.result.slice(-10_000))]),
    "",
    markdownData("Library types", [], areaIndex(entries) || "Empty so far."),
    ...(rules ? ["", markdownData("My rules for everything", [], rules)] : []),
  ].join("\n");
}
