import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { smartExcerptCommandOutput } from "../terminal/output-fold";
import { redactKnown } from "../util/redact";
import { lineCount, truncateLines, truncateMiddle } from "../util/truncate";
import type { ToolLimits } from "./types";

const DEFAULT_MAX_OUTPUT_BYTES = 50_000;
const COMMAND_INLINE_MAX_BYTES = 16_000;
const COMMAND_INLINE_MAX_LINES = 600;

export interface ToolLog {
  excerpt: string;
  path: string;
  truncated: boolean;
}

export interface ToolLogInput {
  toolName: string;
  callId: string;
  text: string;
  logDir: string;
  limits: ToolLimits;
  existingPath?: string;
  secrets?: readonly string[];
}

function sanitizeName(value: string): string {
  return value.replace(/[^A-Za-z0-9_-]/g, "_").slice(0, 80) || "tool";
}

export async function writeToolLog(input: ToolLogInput): Promise<ToolLog> {
  const name = `${sanitizeName(input.toolName)}-${sanitizeName(input.callId)}-${crypto.randomUUID()}.log`;
  const path = input.existingPath ?? join(input.logDir, name);
  if (!input.existingPath) {
    await mkdir(input.logDir, { recursive: true });
    await Bun.write(path, redactKnown(input.text, input.secrets ?? []));
  }
  if (input.toolName === "read") {
    return { excerpt: input.text, path, truncated: false };
  }
  if (input.toolName === "bash" || input.toolName === "terminal") {
    const useCompactDefault = input.limits.maxOutputBytes === DEFAULT_MAX_OUTPUT_BYTES;
    const maxBytes = useCompactDefault ? COMMAND_INLINE_MAX_BYTES : input.limits.maxOutputBytes;
    const maxLines = useCompactDefault
      ? Math.min(input.limits.maxOutputLines, COMMAND_INLINE_MAX_LINES)
      : input.limits.maxOutputLines;
    const totalLines = lineCount(input.text);
    const footer = `\n[full output: ${path}, ${totalLines} lines]`;
    const footerBytes = Buffer.byteLength(footer, "utf8");
    const includeFooter = maxBytes > footerBytes + 128;
    const excerptBudget = includeFooter ? maxBytes - footerBytes : maxBytes;
    const excerpt = smartExcerptCommandOutput(input.text, excerptBudget, maxLines);
    const text = excerpt.truncated && includeFooter ? `${excerpt.text}${footer}` : excerpt.text;
    return { excerpt: text, path, truncated: excerpt.truncated };
  }
  const byLines = truncateLines(input.text, input.limits.maxOutputLines);
  const byBytes = truncateMiddle(byLines.text, input.limits.maxOutputBytes);
  return { excerpt: byBytes.text, path, truncated: byLines.truncated || byBytes.truncated };
}
