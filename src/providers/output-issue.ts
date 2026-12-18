import { z } from "zod";
import { HarnessError } from "../errors";
import { isObject, parseToolArgs, unwrapToolObject } from "../util/json";
import { ProviderResponseError, responseOfError } from "./response";

// Only failures of generated output. Protocol mismatches, refusals and request errors stay fatal.
const OutputIssueSchema = z.enum([
  "unknown_tool_call",
  "incomplete_tool_call",
  "incomplete_tool_arguments",
  "missing_tool_call",
  "duplicate_tool_call_id",
  "reasoning_only",
  "empty_completion",
  "empty_body",
  "malformed_json",
  "invalid_chunk",
  "missing_terminal",
]);
export type OutputIssue = z.infer<typeof OutputIssueSchema>;

export class ModelOutputError extends HarnessError {
  constructor(
    readonly issue: OutputIssue,
    message = `Invalid model response: ${issue}`,
  ) {
    super("provider_failed", message);
  }
}

// The wire protocol cannot decide whether a partial call is safe to execute.
export function toolArgumentObject(value: unknown): Record<string, unknown> {
  const args = unwrapToolObject(parseToolArgs(value, { allowTruncated: false }));
  if (!isObject(args)) throw new ModelOutputError("incomplete_tool_arguments");
  return args;
}

export function outputIssue(error: unknown): OutputIssue | undefined {
  if (error instanceof ModelOutputError) return error.issue;
  if (
    !(error instanceof ProviderResponseError) &&
    !(error instanceof HarnessError && "kind" in error && error.kind === "invalid")
  )
    return undefined;
  if (
    ("providerCode" in error && error.providerCode !== undefined) ||
    ("status" in error && error.status !== undefined) ||
    ("limitKind" in error && error.limitKind !== undefined)
  )
    return undefined;
  const response = responseOfError(error);
  if (response?.status !== "failed" || response.requested === false) return undefined;
  return OutputIssueSchema.safeParse(response.outcome).data;
}
