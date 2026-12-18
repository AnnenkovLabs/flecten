import available from "../../../prompts/loop/repair-available.md" with { type: "text" };
import empty from "../../../prompts/loop/repair-empty.md" with { type: "text" };
import noTools from "../../../prompts/loop/repair-no-tools.md" with { type: "text" };
import template from "../../../prompts/loop/repair-output.md" with { type: "text" };
import single from "../../../prompts/loop/repair-single-step.md" with { type: "text" };
import tool from "../../../prompts/loop/repair-tool-call.md" with { type: "text" };
import { HarnessError } from "../../errors";
import type { OutputIssue } from "../../providers/output-issue";
import type { ToolSchema } from "../../providers/types";
import type { Message, ToolResult, UserMessage } from "../types";

export interface RecoveryRequest {
  omit: number;
  singleStep: boolean;
  notice: UserMessage;
}

function guidance(
  issue: OutputIssue | undefined,
  tools: ToolSchema[],
  singleStep: boolean,
): string {
  if (!tools.length) return noTools.trim();
  const visible = tools.map(({ name }) => name).join(", ");
  const answer =
    issue === "reasoning_only" || issue === "empty_completion" || issue === "empty_body";
  return [
    answer ? empty.trim() : tool.trim(),
    visible.length <= 1024 ? available.trim().replace("{{tools}}", () => visible) : "",
    singleStep ? single.trim() : "",
  ]
    .filter(Boolean)
    .join("\n\n");
}

/** Only the executor can attest to a pre-execution rejection. Tool-supplied error
 * codes, cancellation, policy denials and failed writes are never rewind points. */
export class OutputRecovery {
  readonly rejectedInputs = new WeakSet<ToolResult>();
  #tail: Message[] = [];
  #rounds = 0;

  observe(messages: Message[], results: ToolResult[]): void {
    const start = messages.length - results.length - 1;
    const assistant = messages[start];
    if (
      !results.length ||
      !results.every((result) => this.rejectedInputs.has(result)) ||
      assistant?.role !== "assistant" ||
      assistant.toolCalls.length !== results.length
    ) {
      this.#clear();
      return;
    }
    if (!this.#matches(messages, start)) this.#clear();
    this.#tail.push(...messages.slice(start));
    this.#rounds++;
  }

  #matches(messages: Message[], end: number): boolean {
    return this.#tail.every((message, i) => messages[end - this.#tail.length + i] === message);
  }

  #clear(): void {
    this.#tail = [];
    this.#rounds = 0;
  }

  /** A request-only view. Never splice the journal, user input or completed operations. */
  request(
    messages: Message[],
    tools: ToolSchema[],
    issue: OutputIssue | undefined,
    attempts: number,
  ): RecoveryRequest | undefined {
    if (!this.#matches(messages, messages.length)) this.#clear();
    if (this.#rounds > 2) {
      throw new HarnessError(
        "provider_failed",
        "Tool input validation failed on three consecutive steps. No calls from these steps ran.",
      );
    }
    if (!issue && !this.#rounds) return undefined;
    const singleStep = this.#rounds >= 2 || attempts >= 2;
    const content = template
      .trim()
      .replace("{{guidance}}", () => guidance(issue, tools, singleStep));
    return {
      omit: singleStep ? this.#tail.length : 0,
      singleStep,
      notice: { role: "user", synthetic: true, ephemeral: true, content },
    };
  }
}
