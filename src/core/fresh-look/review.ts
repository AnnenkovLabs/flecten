import reviewPrompt from "../../../prompts/fresh-look/review.md" with { type: "text" };
import { FRESH_LOOK_AGENT, type Opinion, OpinionSchema } from "../../../shared/fresh-look";
import type { TaskToolContext } from "../../tools/task/run";
import { markdownExcerpt } from "../../util/markdown";
import type { LoopOptions } from "../loop/types";
import { SubagentRegistry } from "../subagents/registry";
import { SubagentRunner } from "../subagents/runner";
import type { Message } from "../types";
import type { WorkTrace } from "./trace";

// ponytail: fixed excerpts of long requests and outputs; the reviewer opens files for the rest.
const MAX_REQUEST_BYTES = 24_000;
const MAX_REPORT_BYTES = 16_000;
const MAX_COMMAND_BYTES = 2_000;
const MAX_FILES = 200;

/** Kept out of the model's own catalog: the author does not choose or brief its reviewer. */
const reviewer = new SubagentRunner(
  new SubagentRegistry([
    {
      id: FRESH_LOOK_AGENT,
      name: "Fresh look",
      description: "Independent read-only look at a result that its author calls finished.",
      systemPrompt: reviewPrompt.trim(),
      allowedTools: ["read", "grep", "glob", "lsp"],
      permissions: [
        { action: "read", policy: "allow" },
        { action: "write", policy: "deny" },
        { action: "shell", policy: "deny" },
        { action: "network", policy: "deny" },
      ],
      budget: {},
      resultSchema: OpinionSchema,
    },
  ]),
);

export interface Exchange {
  objection: string;
  answer: string;
}

/** The user's own messages. Harness notices carry no time of sending. */
function requests(messages: readonly Message[]): string {
  return messages
    .flatMap((message) =>
      message.role === "user" && !message.synthetic && message.sentAt !== undefined
        ? [message.content]
        : [],
    )
    .join("\n\n---\n\n");
}

export function reviewMaterial(
  messages: readonly Message[],
  report: string,
  trace: WorkTrace,
  earlier: readonly Exchange[],
): string {
  const files = trace.files.slice(-MAX_FILES);
  return [
    markdownExcerpt(
      "What was asked",
      [["Order", "oldest first, later messages win"]],
      requests(messages),
      MAX_REQUEST_BYTES,
    ),
    markdownExcerpt("What the author reports", [], report, MAX_REPORT_BYTES),
    ...(files.length > 0
      ? [`## Files the author changed\n\n${files.map((path) => `- ${path}`).join("\n")}`]
      : []),
    ...trace.commands.map(({ call, result }) =>
      markdownExcerpt(
        "Command the author ran",
        [
          ["Input", JSON.stringify(call.args).slice(0, MAX_COMMAND_BYTES)],
          ["Outcome", result.ok ? "succeeded" : "failed"],
        ],
        [result.output, result.error].filter(Boolean).join("\n"),
        MAX_COMMAND_BYTES,
      ),
    ),
    ...earlier.flatMap(({ objection, answer }) => [
      markdownExcerpt("Earlier objection", [], objection, MAX_REPORT_BYTES),
      markdownExcerpt("What the author did and answered", [], answer, MAX_REPORT_BYTES),
    ]),
  ].join("\n\n");
}

/** Runs as a child of the chat, so its transcript, cost and time are visible like any other. */
export async function takeFreshLook(
  material: string,
  options: LoopOptions,
): Promise<Opinion | { error: string }> {
  const signal = options.stopSignal
    ? AbortSignal.any([options.signal, options.stopSignal])
    : options.signal;
  const context: TaskToolContext = { ...options.toolContext, signal };
  const { subagents, subagentRunnerFactory: factory } = context;
  if (!factory || !subagents) return { error: "no reviewer is available in this session" };
  const { runChild } = factory(context);
  const task = subagents.start(
    { agent: FRESH_LOOK_AGENT, prompt: material },
    // Without the team chat: an author who can talk to the reviewer spoils the fresh look.
    { runner: reviewer, runChild: ({ chat: _, ...request }) => runChild(request) },
    context.sessionId,
    `call_${crypto.randomUUID()}`,
  );
  const stop = (): void => {
    subagents.stop(task.info.id);
  };
  if (signal.aborted) stop();
  else signal.addEventListener("abort", stop, { once: true });
  try {
    const result = await task.promise;
    // The author gets the opinion itself, not a status line about a finished child.
    subagents.inbox.updates.delete(task.info.id);
    return result.ok
      ? OpinionSchema.parse(result.data)
      : { error: result.error ?? "the reviewer failed" };
  } finally {
    signal.removeEventListener("abort", stop);
  }
}
