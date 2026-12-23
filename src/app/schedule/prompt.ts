import header from "../../../prompts/schedule-wake.md" with { type: "text" };
import type { ScheduleEntry } from "../../../shared/schedule";
import { wrapUntrusted } from "../../core/loop/tool-message";
import { type JobView, jobLine } from "../../tools/jobs/view";
import { durationText, localDateTime } from "../../util/local-time";
import { redact } from "../../util/redact";
import type { MonitorReport } from "./monitor";

/** Being this late is worth telling: the task may mean something else by now. */
const LATE_MS = 120_000;

/** News of a chat that lives only as long as Flecten does. */
export type News = { kind: "monitor"; report: MonitorReport } | { kind: "job"; job: JobView };

function scheduled(entry: ScheduleEntry, now: number) {
  // "Run now" comes before the planned time.
  const due = entry.nextRun ? Math.min(Date.parse(entry.nextRun), now) : now;
  return [
    `## ${entry.wake ? "Wake-up" : "Scheduled task"}: ${entry.title}`,
    "",
    ...(entry.wake ? [] : [`- Schedule id: ${entry.id}`]),
    `- Due: ${localDateTime(due)}`,
    ...(now - due > LATE_MS
      ? [`- Late by: ${durationText(now - due)}, because Flecten was closed or this chat was busy.`]
      : []),
    "",
    entry.prompt,
  ].join("\n");
}

function news(item: News) {
  if (item.kind === "job")
    return [
      "## Background command finished",
      "",
      redact(jobLine(item.job)),
      `Read its output with the \`bash\` tool, op output, id ${item.job.id}.`,
    ].join("\n");
  const { description, job, lines, omitted, ended } = item.report;
  return [
    `## Monitor: ${description}`,
    "",
    `- Job identifier: ${job}`,
    ...(omitted ? [`- Earlier lines left out: ${omitted}`] : []),
    ...(lines.length
      ? ["", wrapUntrusted(redact(lines.join("\n")), { source: "shell", ref: `job ${job}` })]
      : []),
    ...(ended ? ["", ended] : []),
  ].join("\n");
}

/** One internal run for everything that waited for a chat. */
export function wakePrompt(entries: readonly ScheduleEntry[], items: readonly News[], now: number) {
  return [header.trim(), ...entries.map((entry) => scheduled(entry, now)), ...items.map(news)].join(
    "\n\n",
  );
}
