import { stat } from "node:fs/promises";
import { estimateTokens, PROFILE_4 } from "../../context";
import type { PermissionEngine } from "../../security/permissions";
import type { SandboxPolicy } from "../../security/sandbox";
import type { ToolContext } from "../../tools/types";
import { displayPath } from "../../tools/util/paths";
import type { ReadTracker } from "../../tools/util/read-tracker";
import { markdownData } from "../../util/markdown";
import { redactKnown } from "../../util/redact";
import type { Message } from "../types";
import { carriedPlan } from "./carried-plan";

const MAX_RESTORE_FILES = 5;
const MAX_LINES_PER_FILE = 120;
const MAX_LINE_CHARS = 240;
const MAX_FILE_BYTES = 256 * 1024;
const MAX_RESTORE_TOKENS = 8_000;

function extractLatestTodos(messages: readonly Message[]): string | undefined {
  for (let i = messages.length - 1; i >= 0; i -= 1) {
    const msg = messages[i];
    if (msg?.role === "tool" && msg.name === "todo" && !msg.isError && msg.content.trim()) {
      return msg.content.trim();
    }
  }
  return undefined;
}

function scrub(
  text: string,
  secrets: readonly string[],
  providerProtection: ToolContext["providerProtection"],
): string {
  const redacted = redactKnown(text, secrets);
  return providerProtection ? providerProtection.vault.protect(redacted) : redacted;
}

/**
 * Builds a bounded post-compaction working-set addendum containing the active todo list and
 * excerpts of up to 5 most recently read/edited workspace files so the model does not wake up blind.
 * An approved plan comes first and whatever the budget.
 */
export async function buildWorkingSetRecovery(options: {
  cwd?: string;
  reads?: ReadTracker;
  sandbox?: SandboxPolicy | undefined;
  permissions?: PermissionEngine | undefined;
  secrets?: readonly string[] | undefined;
  providerProtection?: ToolContext["providerProtection"];
  priorMessages: readonly Message[];
  budgetTokens: number;
  sessionId?: string;
  approvalSessionId?: string;
  contextLimit?: number;
}): Promise<string> {
  const plan = await carriedPlan(options);
  const cap = Math.min(MAX_RESTORE_TOKENS, Math.max(0, Math.floor(options.budgetTokens)));
  if (cap < 256) return plan;

  const secrets = options.secrets ?? [];
  const sections: string[] = [];
  let usedTokens = 0;

  const todos = extractLatestTodos(options.priorMessages);
  if (todos) {
    const safeTodos = scrub(todos, secrets, options.providerProtection);
    const todoBlock = `### Active Todo List\n\n${safeTodos}`;
    const cost = estimateTokens(todoBlock, PROFILE_4).tokens;
    if (cost <= cap) {
      sections.push(todoBlock);
      usedTokens += cost;
    }
  }

  const recent = options.reads?.recentPaths(MAX_RESTORE_FILES) ?? [];
  const cwd = options.cwd ?? ".";
  const fileBlocks: string[] = [];

  for (const fullPath of recent) {
    const remaining = cap - usedTokens;
    if (remaining < 200) break;
    try {
      if (options.sandbox) {
        const decision = await options.sandbox.checkRead(fullPath);
        if (!decision.allowed) continue;
      }
      if (
        options.permissions?.check({
          action: "read",
          tool: "read",
          path: fullPath,
          paths: [fullPath],
          cwd,
          safety: "bounded",
        }).policy === "deny"
      ) {
        continue;
      }
      const info = await stat(fullPath);
      if (!info.isFile() || info.size === 0 || info.size > MAX_FILE_BYTES) continue;
      const text = await Bun.file(fullPath).text();
      if (text.includes("\0")) continue;
      const safeText = scrub(text, secrets, options.providerProtection);
      const lines = safeText.split("\n").map((line) => {
        const clean = line.endsWith("\r") ? line.slice(0, -1) : line;
        return clean.length > MAX_LINE_CHARS ? `${clean.slice(0, MAX_LINE_CHARS)}...` : clean;
      });
      const shown = lines.slice(0, MAX_LINES_PER_FILE);
      const numbered = shown.map((line, idx) => `${idx + 1}: ${line}`).join("\n");
      const more =
        lines.length > MAX_LINES_PER_FILE
          ? `\n[... ${lines.length - MAX_LINES_PER_FILE} more lines; use read with offset=${MAX_LINES_PER_FILE + 1}]`
          : "";
      const rel = displayPath(cwd, fullPath);
      const block = markdownData("File excerpt", [["Path", rel]], `${numbered}${more}`);
      const cost = estimateTokens(block, PROFILE_4).tokens;
      if (usedTokens + cost > cap) continue;
      fileBlocks.push(block);
      usedTokens += cost;
    } catch {}
  }

  if (fileBlocks.length > 0) {
    sections.push(
      `### Recently Active Files (Restored After Compaction)\n\n${fileBlocks.join("\n\n")}`,
    );
  }
  if (sections.length === 0) return plan;
  return `${plan}\n\n## Restored Working Set\n\n${sections.join("\n\n")}`;
}
