import { z } from "zod";
import { LinesInboxItemSchema, type LinesTask } from "../../shared/lines";
import { PendingQuestionSchema, QuestionAnswerSchema } from "../../shared/question";
import { iso } from "./files";
import type { Line } from "./line";
import type { LinesRuntime } from "./runtime";

export const Approval = z.object({
  id: z.string(),
  tool: z.string(),
  target: z.string(),
  reason: z.string(),
  action: z.string().optional(),
  /** The permission engine requires the person's own answer, whatever any rule says. */
  humanOnly: z.boolean().optional(),
  /** Destructive operations the request carries; the ids are those of `DEFAULT_DESTRUCTIVE_RULES`. */
  risks: z.array(z.object({ id: z.string(), label: z.string().optional() })).optional(),
  cwd: z.string().optional(),
  callId: z.string().optional(),
  /** A plain sentence on what the command does, once the small model has written one. */
  explanation: z.string().optional(),
  createdAt: z.number().optional(),
});
export const Pending = z.union([
  z.object({ approval: Approval }),
  z.object({ question: PendingQuestionSchema }),
]);
type Request = z.infer<typeof Pending>;
const Response = z.union([
  z.object({ approval: z.enum(["allow_once", "deny"]), feedback: z.string().optional() }),
  z.object({ answers: QuestionAnswerSchema.array() }),
  z.object({ thread: z.enum(["done", "cancelled"]), reason: z.string().min(1) }),
]);
const itemSchema = LinesInboxItemSchema.extend({
  questions: PendingQuestionSchema.shape.questions.optional(),
  callId: z.string().optional(),
});
type Item = z.infer<typeof itemSchema>;

/** What the person did with a request, for the activity list. */
function answered(item: Item, response: z.infer<typeof Response>) {
  // The line's own requests come from these two tools; a question already has a header in words.
  const own = { github: "GitHub", desktop: "Flamewake" };
  const title = item.task ?? own[item.title as keyof typeof own];
  const about = {
    ...(title ? { title } : {}),
    ...(item.project ? { project: item.project } : {}),
  };
  if ("thread" in response)
    return {
      act: response.thread === "done" ? ("person.done" as const) : ("person.cancelled" as const),
      note: response.reason,
    };
  if ("approval" in response)
    return {
      ...about,
      act: response.approval === "deny" ? ("person.denied" as const) : ("person.allowed" as const),
      note: item.detail,
    };
  return { ...about, act: "person.answered" as const };
}

export class Inbox {
  private requests = new Map<string, Item>();
  constructor(private home: LinesRuntime) {}

  /** `task` is the task that asks; without one the line itself does. */
  add(line: Line, pending: Request, task?: LinesTask) {
    const project = task?.project;
    const sessionId = task?.sessionId ?? line.book.sessionId;
    const lineId = line.book.line.id;
    const approval = "approval" in pending ? pending.approval : undefined;
    const question = "question" in pending ? pending.question : undefined;
    const request = "approval" in pending ? pending.approval : pending.question;
    const kind = approval ? "approval" : project ? "question" : "ask";
    const id = [kind, lineId, request.id].join(":");
    this.requests.set(
      id,
      itemSchema.parse({
        id,
        kind,
        lineId,
        project,
        sessionId,
        requestId: request.id,
        at: iso(request.createdAt),
        title: (approval?.tool ?? question?.questions[0]?.header)?.slice(0, 200),
        detail: (approval
          ? approval.target || approval.tool
          : question?.questions.map((q) => q.question).join("\n")
        )?.slice(0, 2000),
        task: task?.title,
        action: approval?.action,
        explanation: approval?.explanation?.slice(0, 200),
        risks: approval?.risks,
        cwd: approval?.cwd,
        callId: approval?.callId,
        questions: question?.questions,
        options: question?.questions.flatMap((q) => q.options.map((o) => o.label)),
      }),
    );
    this.home.changed();
  }

  clear(sessionId: string, requestId?: string) {
    for (const [id, item] of this.requests)
      if (item.sessionId === sessionId && (!requestId || item.requestId === requestId)) {
        this.requests.delete(id);
        this.home.changed();
      }
  }

  explain(sessionId: string, { callId, text }: { callId: string; text: string }) {
    for (const item of this.requests.values())
      if (item.sessionId === sessionId && item.callId === callId) {
        item.explanation = text.slice(0, 200);
        this.home.changed();
      }
  }

  transfer(sessionId: string, lineId: string) {
    for (const item of [...this.requests.values()])
      if (item.sessionId === sessionId) {
        this.requests.delete(item.id);
        const id = [item.kind, lineId, item.requestId].join(":");
        this.requests.set(id, { ...item, id, lineId });
      }
  }

  list(): Item[] {
    const items = [...this.requests.values()];
    for (const { book } of this.home.lines) {
      const lineId = book.line.id;
      for (const thread of book.open)
        if (thread.waitingOn === "person")
          items.push({
            id: `thread:${lineId}:${thread.id}`,
            lineId,
            kind: "thread",
            title: thread.title,
            detail: thread.description,
            at: thread.updatedAt,
            requestId: thread.id,
          });
    }
    return items.sort((a, b) => Date.parse(b.at) - Date.parse(a.at));
  }

  async respond(id: string, raw: unknown) {
    const item = this.list().find((i) => i.id === id);
    if (!item?.requestId) throw new Error("Unknown inbox item.");
    const { kind, requestId, project, sessionId } = item;
    const line = this.home.find(item.lineId);
    const response = Response.parse(raw);
    if (kind === "thread" && "thread" in response)
      await line.book.close(requestId, response.thread, response.reason);
    else if (kind === "ask" && "answers" in response)
      await this.home.options.pool.send({
        type: "question.respond",
        sessionId: line.book.sessionId,
        id: requestId,
        answers: response.answers,
      });
    else if (kind === "approval" && "approval" in response && !project)
      await this.home.options.pool.send({
        type: "approval.respond",
        sessionId: line.book.sessionId,
        id: requestId,
        decision: response.approval,
        ...(response.feedback ? { feedback: response.feedback } : {}),
      });
    else if (kind === "approval" && "approval" in response)
      await line.tasks.perform(
        {
          operation: "approve",
          project,
          sessionId,
          approvalId: requestId,
          decision: response.approval,
          feedback: response.feedback,
        },
        line.signal,
        true,
      );
    else if (kind === "question" && "answers" in response)
      await line.tasks.perform(
        {
          operation: "answer",
          project,
          sessionId,
          questionId: requestId,
          answers: response.answers,
        },
        line.signal,
        true,
      );
    else throw new Error("Invalid inbox response.");
    this.requests.delete(id);
    line.book.entry({
      kind: "action",
      ...answered(item, response),
      source: item.title,
      decision: "silent",
      background: false,
      reason:
        "approval" in response
          ? response.approval
          : "thread" in response
            ? `${response.thread}: ${response.reason}`
            : `Answered ${kind}`,
    });
    await line.book.save("journal");
  }
}
