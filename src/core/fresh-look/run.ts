import disagrees from "../../../prompts/fresh-look/disagrees.md" with { type: "text" };
import open from "../../../prompts/fresh-look/open.md" with { type: "text" };
import skipped from "../../../prompts/fresh-look/skipped.md" with { type: "text" };
import { pushSyntheticNotice } from "../loop/turn";
import type { LoopOptions, LoopResult } from "../loop/types";
import { runAgent } from "../services/agent";
import { BUDGET_ABORT } from "../session/budget";
import { type Exchange, reviewMaterial, takeFreshLook } from "./review";
import { WorkTrace } from "./trace";

function withNote(result: LoopResult, template: string, reason: string): LoopResult {
  const note = template.trim().replace("{{reason}}", () => reason);
  return { ...result, summary: [result.summary, note].filter(Boolean).join("\n\n") };
}

/**
 * Persistent: "finished" is a claim, and someone without the history checks it. The run goes on
 * while a disagreement leads to new work. There is no round limit: time and budget belong to
 * the user, and an author that only repeats itself ends the run with both positions reported.
 */
export async function runUntilAgreed(prompt: string, options: LoopOptions): Promise<LoopResult> {
  const { freshLook } = options;
  if (options.difficulty !== "persistent" || !freshLook) return runAgent(prompt, options);
  const trace = new WorkTrace();
  const watched: LoopOptions = {
    ...options,
    emit: (event) => {
      trace.observe(event);
      options.emit(event);
    },
  };
  const stopped = () =>
    options.stopSignal?.aborted ||
    (options.signal.aborted && options.signal.reason !== BUDGET_ABORT);
  const earlier: Exchange[] = [];
  let result = await runAgent(prompt, watched);
  while (result.stopReason === "done" || result.stopReason === "end") {
    if (stopped()) return { ...result, stopReason: "stopped" };
    const last = earlier.at(-1);
    const report = result.summary || result.lastText;
    if (last) {
      if (!trace.worked) return withNote(result, open, last.objection);
      last.answer = report;
    }
    if (!(await freshLook())) return result;
    const limit = options.budgetExhausted?.();
    const opinion = limit
      ? { error: limit }
      : await takeFreshLook(reviewMaterial(result.messages, report, trace, earlier), options);
    if (stopped()) return { ...result, stopReason: "stopped" };
    if ("error" in opinion) return withNote(result, skipped, opinion.error);
    if (opinion.verdict === "agree") return result;

    earlier.push({ objection: opinion.reason, answer: "" });
    trace.expectAnswer();
    options.goal?.reopen();
    options.emit({ type: "turn.finished", turn: result.turns, reason: "critic_repair" });
    const notice = disagrees.trim().replace("{{reason}}", () => opinion.reason);
    pushSyntheticNotice(result.messages, notice, options);
    result = await runAgent(prompt, { ...watched, messages: result.messages, resume: result });
  }
  return result;
}
