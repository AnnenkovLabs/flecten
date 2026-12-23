// `plan_submit`: the written plan goes to the user, and their review comes back.
import { rm } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import submitDescription from "../../../../prompts/agent-tools/plan_submit.md" with {
  type: "text",
};
import approvedNotice from "../../../../prompts/plan-approved.md" with { type: "text" };
import compactFocus from "../../../../prompts/plan-compact-focus.md" with { type: "text" };
import {
  PLAN_CHANGE,
  PLAN_START,
  type PlanComment,
  type PlanData,
  type PlanDocument,
} from "../../../../shared/plan";
import { defineTool, type Tool } from "../../../tools/types";
import type { AgentHost } from "../host";
import { changedLines, planDiff } from "./changes";
import { joinTitle, splitTitle } from "./document";
import { approvedPath, draftPath, planWrites, readPlan, reviewedPath, writePlan } from "./files";
import { chatOf, PLAN_TOOL, planningSwitch } from "./shared";

const quoted = (text: string) => text.split("\n").join("\n  > ");

const listed = (comments: readonly PlanComment[]) =>
  comments
    .map(
      ({ section, quote, comment }) =>
        `- Section "${section || "(start)"}"${quote ? `:\n  > ${quoted(quote)}` : ""}\n  ${comment.split("\n").join("\n  ")}`,
    )
    .join("\n");

export function submitTool(host: AgentHost): Tool {
  const planning = planningSwitch(host);
  return defineTool<Record<string, never>>({
    ...PLAN_TOOL,
    name: "plan_submit",
    description: submitDescription,
    // The user may read the plan tomorrow.
    timeoutMs: () => 24 * 60 * 60_000,
    schema: z.strictObject({}),
    async execute(_args, context) {
      if (!context.questions)
        return {
          ok: false,
          output: "",
          error: "Nobody can be asked from here. Put the plan in your reply instead.",
        };
      const chatId = chatOf(context);
      const path = draftPath(chatId);
      // Behind the writes of the same reply.
      const saved = await planWrites.run(() => readPlan(context.cwd, path), context.signal);
      const { title = "Plan", body } = splitTitle(saved ?? "");
      if (!body)
        return {
          ok: false,
          output: "",
          error: "There is no plan yet. Write it with plan_write, then submit it.",
        };
      await planning(context, true);
      const reviewed = await readPlan(context.cwd, reviewedPath(chatId));
      const shown: PlanDocument = {
        title,
        text: body,
        path,
        ...(reviewed ? { changed: changedLines(splitTitle(reviewed).body, body) } : {}),
      };
      const answer = await context.questions.ask(
        {
          id: `q_${crypto.randomUUID()}`,
          ...(context.callId ? { callId: context.callId } : {}),
          ...(context.permissionActor ? { actor: context.permissionActor } : {}),
          questions: [
            {
              id: "plan",
              header: "Plan",
              kind: "plan",
              question: title,
              options: [{ label: PLAN_START }, { label: PLAN_CHANGE }],
              plan: shown,
            },
          ],
        },
        context.signal,
      );
      if (answer.status === "aborted")
        return {
          ok: false,
          output: "",
          error: "The run stopped before the user decided. Plan mode is still on.",
        };

      const given = answer.answers[0];
      const review = given?.plan;
      const note = (review?.note ?? given?.customText ?? answer.note)?.trim();
      const comments = review?.comments ?? [];
      const edited = review?.text?.trim();
      const text = edited || body;
      const userEdit = text === body ? "" : planDiff(body, text);
      if (userEdit) await writePlan(context.cwd, path, joinTitle(title, text));
      const notes = [
        userEdit &&
          `The user edited the plan. The file now holds their version; what they changed:\n\n${userEdit}`,
        comments.length > 0 && `Their comments:\n\n${listed(comments)}`,
        note && `Their message:\n\n${note}`,
      ]
        .filter(Boolean)
        .join("\n\n");
      const data = (status: PlanData["status"], extra?: Partial<PlanData>): PlanData => ({
        kind: "plan",
        status,
        title,
        text,
        path,
        // The marks count lines of the submitted text, so an edit drops them.
        ...(shown.changed && !userEdit ? { changed: shown.changed } : {}),
        ...(note ? { feedback: note } : {}),
        ...(comments.length > 0 ? { comments } : {}),
        ...extra,
      });

      if (answer.status === "dismissed")
        return {
          ok: true,
          output: `The user closed the plan without approving it. Plan mode is still on; wait for their direction.${notes ? `\n\n${notes}` : ""}`,
          data: data("dismissed"),
        };

      const start =
        review?.start ??
        (!note && comments.length === 0 && given?.values.includes(PLAN_START) ? "here" : undefined);
      if (!start) {
        await writePlan(context.cwd, reviewedPath(chatId), joinTitle(title, text));
        return {
          ok: true,
          output: `The user wants the plan changed. Plan mode is still on: revise the sections this touches with plan_write, then call plan_submit.\n\n${notes || "They did not say what to change: ask them."}`,
          data: data("changes"),
        };
      }

      await rm(join(context.cwd, reviewedPath(chatId)), { force: true });
      if (start === "chat") {
        await planning(context, false);
        return {
          ok: true,
          output:
            "The user started this work in a new chat, which has the full plan. Plan mode is over and the work is not yours to carry out here: say where it went in one line.",
          data: data("moved", review?.chatId ? { chatId: review.chatId } : {}),
        };
      }
      const file = approvedPath(chatId);
      await writePlan(context.cwd, file, joinTitle(title, text));
      await planning(context, false, file);
      // Scheduled for the next model step, after this result is in the history.
      let uncompacted = "";
      if (start === "clean")
        await host
          .command("context.compact", { sessionId: chatId, focus: compactFocus.trim() })
          .catch((error: unknown) => {
            uncompacted = `\n\nThe discussion could not be compacted: ${error instanceof Error ? error.message : String(error)}`;
          });
      return {
        ok: true,
        output: `${approvedNotice.trim().replace("{{path}}", () => file)}${notes ? `\n\n${notes}` : ""}${uncompacted}\n\n${joinTitle(title, text)}`,
        data: data("approved", { path: file }),
      };
    },
  });
}
