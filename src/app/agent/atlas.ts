import { z } from "zod";
import cardDeleteDescription from "../../../prompts/agent-tools/atlas_card_delete.md" with {
  type: "text",
};
import deleteDescription from "../../../prompts/agent-tools/atlas_delete.md" with { type: "text" };
import linkDescription from "../../../prompts/agent-tools/atlas_link_chat.md" with { type: "text" };
import proposalsDescription from "../../../prompts/agent-tools/atlas_list_proposals.md" with {
  type: "text",
};
import trashDescription from "../../../prompts/agent-tools/atlas_list_trash.md" with {
  type: "text",
};
import moveDescription from "../../../prompts/agent-tools/atlas_move.md" with { type: "text" };
import restoreDescription from "../../../prompts/agent-tools/atlas_restore.md" with {
  type: "text",
};
import unfinishedDescription from "../../../prompts/agent-tools/atlas_unfinished.md" with {
  type: "text",
};
import {
  AtlasDocumentSchema,
  AtlasPathSchema,
  AtlasProposalSchema,
  AtlasTrashItemSchema,
  AtlasUnfinishedSchema,
  type LocalAtlasSpace,
} from "../../../shared/atlas";
import { Atlas } from "../../atlas/atlas";
import { AtlasError, checkedPath, documentKind } from "../../atlas/files";
import { filePage, writePage } from "../../atlas/frontmatter";
import { defineTool, type Tool, type ToolContext } from "../../tools/types";
import type { CommandType } from "../server-handlers";
import type { AppInfo } from "../service-types";
import { boardTool } from "./atlas/board";
import { defaultSpace, spaceArgument as space } from "./atlas/space";
import type { AgentHost } from "./host";

const PROBLEMS: Record<AtlasError["code"], string> = {
  not_found:
    "Atlas has nothing at that path or id. List the spaces with the atlas tool, or atlas_list_trash for deleted items.",
  exists: "Something already has that name. Choose another path.",
  invalid_path:
    "That path does not fit. Paths are relative to the space root, pages end in .md, canvases in .canvas, boards are boards/<name>.",
  conflict: "It changed meanwhile. Read it again and retry.",
};

const path = AtlasPathSchema.describe("Path relative to the space root, such as specs/auth.md.");
const chat = (context: ToolContext) => context.approvalSessionId ?? context.sessionId;
const ok = (output: string) => ({ ok: true, output });
const fromFiles = () => ({ source: "file" as const, ref: "Atlas" });

export function atlasTools(host: AgentHost): Tool[] {
  async function run(type: CommandType, args: Record<string, unknown> = {}) {
    try {
      return await host.command(type, args);
    } catch (error) {
      if (error instanceof AtlasError) throw new Error(PROBLEMS[error.code]);
      throw error;
    }
  }

  const spaces = (): LocalAtlasSpace[] =>
    defaultSpace() === "project" ? ["project", "personal"] : ["personal"];

  async function trashed(spaceName: LocalAtlasSpace) {
    const reply = await run("atlas.trash.list", { space: spaceName });
    return z.array(AtlasTrashItemSchema).parse(reply?.items);
  }

  const shared = { group: "atlas", roles: ["talker", "worker"], loading: "rare" } as const;
  const reads = { ...shared, permission: () => "read" as const };
  const writes = { ...shared, mutating: true, permission: () => "write" as const };

  return [
    defineTool({
      ...writes,
      name: "atlas_move",
      description: moveDescription.trim(),
      schema: z.strictObject({ space, from: path, to: path }),
      async execute(args) {
        await run("atlas.move", { ...args, space: args.space ?? defaultSpace() });
        return ok(`Moved ${args.from} to ${args.to}. Wiki links that named it now point there.`);
      },
    }),
    defineTool({
      ...writes,
      name: "atlas_delete",
      description: deleteDescription.trim(),
      schema: z.strictObject({ space, path }),
      risk: (args) => ({
        label: "Delete from Atlas",
        detail: `${args.space ?? defaultSpace()}: ${args.path} moves to the Atlas trash.`,
      }),
      async execute(args) {
        const reply = await run("atlas.delete", { ...args, space: args.space ?? defaultSpace() });
        return ok(
          `Moved ${args.path} to the Atlas trash with id ${String(reply?.id)}. atlas_restore brings it back.`,
        );
      },
    }),
    defineTool({
      ...reads,
      name: "atlas_list_trash",
      description: trashDescription.trim(),
      schema: z.strictObject({}),
      provenance: fromFiles,
      async execute() {
        const lines: string[] = [];
        for (const name of spaces())
          for (const item of await trashed(name))
            lines.push(
              `- id: ${item.id}, space: ${name}, ${item.kind} "${item.title}", path: ${item.path}, deleted: ${item.deletedAt}`,
            );
        return ok(lines.join("\n") || "The Atlas trash is empty.");
      },
    }),
    defineTool({
      ...writes,
      name: "atlas_restore",
      description: restoreDescription.trim(),
      schema: z.strictObject({ id: z.string().min(1).describe("Trash id from atlas_list_trash.") }),
      async execute({ id }) {
        for (const name of spaces()) {
          if (!(await trashed(name)).some((item) => item.id === id)) continue;
          const reply = await run("atlas.trash.restore", { space: name, id });
          return ok(`Restored to ${String(reply?.path)} in the ${name} space.`);
        }
        throw new Error("No deleted item has that id. Call atlas_list_trash for the ids.");
      },
    }),
    defineTool({
      ...writes,
      name: "atlas_link_chat",
      description: linkDescription.trim(),
      schema: z.strictObject({
        space,
        path,
        chatId: z.string().min(1).optional().describe("Chat to link. Default: this chat."),
      }),
      async execute(args, context) {
        const name = args.space ?? defaultSpace();
        const sessionId = args.chatId ?? chat(context);
        if (documentKind(args.path) !== "page") throw new Error("Only a page can link to a chat.");
        const document = AtlasDocumentSchema.parse(
          await run("atlas.read", { space: name, path: args.path }),
        );
        const { settings } = (await run("settings.get")) as { settings: { info: AppInfo } };
        const target = new Atlas(settings.info.cwd, settings.info.projectRoot ?? null).space(name);
        const file = checkedPath(target.root, args.path);
        const { meta } = await filePage(args.path, file, document.text);
        if (meta.author !== "user") {
          await run("atlas.link", { space: name, path: args.path, sessionId });
          return ok(`Linked chat ${sessionId} to ${args.path}.`);
        }
        // The page is the person's own, so the link waits for their review like any other edit.
        const sessions = [...new Set([...(meta.sessions ?? []), sessionId])];
        const { proposal } = await target.agentWrite(
          args.path,
          writePage(args.path, document.text, "user", meta, { sessions }),
          chat(context),
          `Link chat ${sessionId} to this page`,
          context.signal,
        );
        return ok(
          `The user wrote ${args.path}, so the link waits as proposal ${proposal?.id} until they accept it in Atlas.`,
        );
      },
    }),
    boardTool(run, { writes, space }),
    defineTool({
      ...writes,
      name: "atlas_card_delete",
      description: cardDeleteDescription.trim(),
      schema: z.strictObject({
        space,
        board: AtlasPathSchema.describe("Board folder, such as boards/release."),
        id: z.string().min(1).describe("Card id as the board lists it."),
      }),
      risk: (args) => ({
        label: "Delete a board card",
        detail: `Card ${args.id} of ${args.board} moves to the Atlas trash.`,
      }),
      async execute(args) {
        const reply = await run("atlas.card.delete", {
          ...args,
          space: args.space ?? defaultSpace(),
        });
        return ok(
          `Moved card ${args.id} to the Atlas trash with id ${String(reply?.id)}. atlas_restore brings it back.`,
        );
      },
    }),
    defineTool({
      ...reads,
      name: "atlas_unfinished",
      description: unfinishedDescription.trim(),
      schema: z.strictObject({}),
      provenance: fromFiles,
      async execute() {
        const reply = await run("atlas.unfinished");
        const items = z.array(AtlasUnfinishedSchema).parse(reply?.items);
        return ok(
          items
            .map(
              (item) =>
                `- ${item.state}: "${item.title}" (chat ${item.sessionId || "unknown"}${item.sandboxId ? `, sandbox ${item.sandboxId}` : ""}, updated ${item.updatedAt})${item.where ? `. ${item.where}` : ""}`,
            )
            .join("\n") || "Nothing in this project was left unfinished.",
        );
      },
    }),
    defineTool({
      ...reads,
      name: "atlas_list_proposals",
      description: proposalsDescription.trim(),
      schema: z.strictObject({}),
      provenance: fromFiles,
      async execute() {
        const reply = await run("atlas.proposals.list");
        const proposals = z.array(AtlasProposalSchema).parse(reply?.proposals);
        return ok(
          proposals
            .map(
              (item) =>
                `- ${item.id}: ${item.space} ${item.path}, ${item.summary} (${item.createdAt})`,
            )
            .join("\n") || "No proposed changes are waiting for the user.",
        );
      },
    }),
  ];
}
