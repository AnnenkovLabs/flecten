import { z } from "zod";
import {
  LinesJournalEntrySchema,
  type LinesLineState,
  LinesSayArgsSchema,
  LinesSayResultSchema,
  type LinesTask,
  LinesWatchSchema,
} from "../../../../shared/lines";
import { t } from "../i18n.svelte";
import type { RunAction, ThreadItem } from "../types";
import { validRepo } from "./github.svelte";
import { schedule } from "./labels";

const sayResult = LinesSayResultSchema.extend({
  journal: LinesJournalEntrySchema.optional(),
  channels: z.array(z.string()).optional(),
});
const taskRef = z.object({ sessionId: z.string(), project: z.string().optional() });
const watchRef = LinesWatchSchema.pick({ title: true, when: true });
const proposal = z.object({ name: z.string(), body: z.string() });
const githubCall = z.object({
  operation: z.enum(["reply", "check"]),
  repo: z.string().refine(validRepo),
  number: z.number().int().positive(),
});
export type LineCard =
  | { kind: "sent"; name: string; sessionId: string }
  | { kind: "say"; id: string; text: string; result: z.infer<typeof sayResult> }
  | { kind: "task"; task: LinesTask }
  | { kind: "watch"; text: string }
  | { kind: "ask"; action: RunAction }
  | { kind: "github"; repo: string; number: number }
  | { kind: "proposal"; name: string; text: string; description: string };

// A reply's card depends only on its call. `detail` is replaced, never edited, when a call changes.
const replies = new WeakMap<object, LineCard | null>();
function reply(action: RunAction): LineCard | undefined {
  const detail = action.detail;
  if (!detail) return;
  let found = replies.get(detail);
  if (found === undefined) {
    const args = LinesSayArgsSchema.safeParse(detail.input);
    const result = sayResult.safeParse(detail.resultData);
    found =
      args.success && result.success && result.data.delivered && !result.data.held
        ? { kind: "say", id: action.id, text: args.data.text, result: result.data }
        : null;
    replies.set(detail, found);
  }
  return found ?? undefined;
}

function card(action: RunAction, line: LinesLineState): LineCard | undefined {
  const data = action.detail?.resultData;
  const input = action.detail?.input;
  if (action.state !== "succeeded") return;
  switch (action.tool) {
    case "say":
      return reply(action);
    case "delegate": {
      const ref = z
        .union([taskRef, z.object({ task: taskRef }).transform((value) => value.task)])
        .safeParse(data);
      if (!ref.success) return;
      const task = line.tasks.find(
        (task) =>
          task.sessionId === ref.data.sessionId &&
          (!ref.data.project || task.project === ref.data.project),
      );
      if (task) return { kind: "task", task };
      break;
    }
    case "watch": {
      const change = z
        .object({
          operation: z.enum(["create", "update"]),
          id: z.string().optional(),
          watch: watchRef.partial(),
        })
        .safeParse(input);
      const saved = watchRef.safeParse(data);
      const current = change.success
        ? line.watches.find((w) => w.id === change.data.id)
        : undefined;
      const watch = saved.success
        ? saved
        : change.success
          ? watchRef.safeParse({ ...current, ...change.data.watch })
          : undefined;
      if (watch?.success)
        return {
          kind: "watch",
          text: t("Watching: {0}, {1}", [watch.data.title, schedule(watch.data.when)]),
        };
      break;
    }
    case "ask":
      return { kind: "ask", action };
    case "github": {
      const call = githubCall.safeParse(input);
      if (call.success) return { kind: "github", repo: call.data.repo, number: call.data.number };
      break;
    }
    case "skill_propose": {
      const args = proposal.safeParse(input);
      if (!args.success) return;
      const pending = line.proposals.find((p) => p.name === args.data.name);
      if (pending) return { kind: "proposal", ...pending, text: args.data.body };
    }
  }
}

export function conversation(items: ThreadItem[], line: LinesLineState): ThreadItem[] {
  const result: ThreadItem[] = [];
  for (const item of items) {
    if (item.kind === "message" || item.kind === "approval" || item.kind === "error")
      result.push(item);
    if (item.kind !== "run") continue;
    const done = item.summary.finishedAt ?? item.summary.startedAt;
    for (const action of item.summary.list) {
      const lineCard = card(action, line);
      if (lineCard)
        result.push({
          kind: "answer",
          id: action.id,
          text: "text" in lineCard ? lineCard.text : "",
          ...(done ? { at: new Date(done).toISOString() } : {}),
          lineCard,
        });
    }
  }
  return result;
}
