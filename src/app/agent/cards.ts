import { stat } from "node:fs/promises";
import { basename } from "node:path";
import { z } from "zod";
import chapterDescription from "../../../prompts/agent-tools/mark_chapter.md" with { type: "text" };
import findingsDescription from "../../../prompts/agent-tools/report_findings.md" with {
  type: "text",
};
import sendDescription from "../../../prompts/agent-tools/send_file.md" with { type: "text" };
import chatDescription from "../../../prompts/agent-tools/suggest_new_chat.md" with {
  type: "text",
};
import { type AgentCard, CardFindingSchema, type FileCardItem } from "../../../shared/agent-cards";
import { fileTypeFromPath } from "../../../shared/file-preview";
import { defineTool, type Tool, type ToolContext, ToolFailure } from "../../tools/types";
import {
  displayPath,
  isInside,
  resolveToolPath,
  windowsReservedPathError,
} from "../../tools/util/paths";
import { canReadSearchPath } from "../../tools/util/read-permission";
import { canonicalPath } from "../../util/canonical-path";
import { redact } from "../../util/redact";
import { moduleTools } from "./cards/modules";
import type { AgentHost } from "./host";

/** The same boundary as `read`: the project, the scratch folder and approved external folders. */
async function sendable(input: string, context: ToolContext): Promise<FileCardItem> {
  const reserved = windowsReservedPathError(input);
  if (reserved) throw new ToolFailure("validation", reserved);
  const requested = resolveToolPath(context.cwd, input);
  const info = await stat(requested).catch(() => undefined);
  if (!info)
    throw new ToolFailure("validation", `File not found: ${input}. Check the path and send again.`);
  if (!info.isFile())
    throw new ToolFailure("validation", `${input} is not a file. Send the files inside it.`);
  // The canonical target, so a link inside the project cannot hand out a file outside it.
  const path = canonicalPath(requested);
  const roots = [
    ...(context.scratchDir ? [context.scratchDir] : []),
    ...(context.authorizedExternalPaths ?? []),
  ];
  if (!isInside(context.cwd, path, roots) || !(await canReadSearchPath(context, path, "send_file")))
    throw new ToolFailure(
      "permission",
      `${input} may not be read here. Send files from the project or the scratch folder.`,
    );
  const type = fileTypeFromPath(path);
  return {
    path,
    shown: displayPath(context.cwd, path),
    name: basename(path),
    bytes: info.size,
    ...(type?.kind === "image" ? { mediaType: type.mime } : {}),
    outside: !isInside(context.cwd, path),
  };
}

function shown(data: AgentCard, output: string) {
  return { ok: true, output, data };
}

/** Cards an agent puts into its answer. */
export function cardTools(host: AgentHost): Tool[] {
  return [
    ...moduleTools(host),
    defineTool({
      name: "send_file",
      description: sendDescription.trim(),
      group: "cards",
      loading: "large",
      roles: ["talker", "worker"],
      schema: z
        .object({
          paths: z.array(z.string().min(1)).min(1).max(10),
          caption: z
            .string()
            .trim()
            .min(1)
            .max(300)
            .optional()
            .describe("One line above the files"),
        })
        .strict(),
      permission: () => "read",
      execute: async ({ paths, caption }, context) => {
        const files: FileCardItem[] = [];
        // All or nothing: a card that silently drops a file would mislead.
        for (const path of paths) files.push(await sendable(path, context));
        return shown(
          { kind: "file_cards", ...(caption ? { caption: redact(caption) } : {}), files },
          `The user now sees these files as cards:\n${files.map((file) => `- path: ${file.shown}\n  bytes: ${file.bytes}`).join("\n")}`,
        );
      },
    }),
    defineTool({
      name: "suggest_new_chat",
      description: chatDescription.trim(),
      group: "cards",
      loading: "large",
      roles: ["talker"],
      schema: z
        .object({
          title: z.string().trim().min(1).max(72).describe("Name of the chat in the sidebar"),
          brief: z
            .string()
            .trim()
            .min(1)
            .max(8000)
            .describe("The whole task, for a reader who saw none of this chat"),
          reason: z
            .string()
            .trim()
            .min(1)
            .max(300)
            .optional()
            .describe("One sentence for the user: why it is worth a chat"),
        })
        .strict(),
      permission: () => null,
      execute: async ({ title, brief, reason }) =>
        shown(
          {
            kind: "chat_card",
            chatId: `s_${crypto.randomUUID()}`,
            title: redact(title),
            brief: redact(brief),
            ...(reason ? { reason: redact(reason) } : {}),
          },
          "The user now sees a card with a Start button. Nothing runs unless they press it. Continue your own task.",
        ),
    }),
    defineTool({
      name: "report_findings",
      description: findingsDescription.trim(),
      group: "cards",
      loading: "rare",
      roles: ["talker", "worker"],
      schema: z.object({ findings: z.array(CardFindingSchema).min(1).max(30) }).strict(),
      permission: () => null,
      execute: async ({ findings }) =>
        shown(
          {
            kind: "findings_card",
            findings: findings.map((finding) => ({
              ...finding,
              summary: redact(finding.summary),
              failure: redact(finding.failure),
            })),
          },
          `The user now sees ${findings.length} findings as cards. Do not repeat them in your text.`,
        ),
    }),
    defineTool({
      name: "mark_chapter",
      description: chapterDescription.trim(),
      group: "cards",
      loading: "rare",
      roles: ["talker", "worker"],
      schema: z
        .object({
          title: z.string().trim().min(1).max(60),
          summary: z.string().trim().min(1).max(160).optional(),
        })
        .strict(),
      permission: () => null,
      execute: async ({ title, summary }) =>
        shown(
          {
            kind: "chapter_card",
            title: redact(title),
            ...(summary ? { summary: redact(summary) } : {}),
          },
          "Chapter marked.",
        ),
    }),
  ];
}
