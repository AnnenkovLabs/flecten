import { readFile } from "node:fs/promises";
import { z } from "zod";
import description from "../../../prompts/tool-description-atlas.md" with { type: "text" };
import {
  type AtlasBoard,
  AtlasPathSchema,
  AtlasProposalSchema,
  LocalAtlasSpaceSchema,
} from "../../../shared/atlas";
import { productEnv } from "../../../shared/environment.cjs";
import { Atlas } from "../../atlas/atlas";
import { AgentCardSchema } from "../../atlas/boards";
import { checkedPath } from "../../atlas/files";
import { defineTool } from "../types";

const space = LocalAtlasSpaceSchema.optional();
const schema = z.discriminatedUnion("operation", [
  z.object({ operation: z.literal("list") }),
  z.object({ operation: z.literal("read"), space, path: AtlasPathSchema }),
  z.object({
    operation: z.literal("search"),
    space,
    query: z.string().min(1),
    limit: z.number().int().nonnegative().optional(),
  }),
  z.object({
    operation: z.literal("write"),
    space,
    path: AtlasPathSchema,
    text: z.string(),
    summary: AtlasProposalSchema.shape.summary.min(1),
  }),
  AgentCardSchema.extend({ operation: z.literal("card"), space, board: AtlasPathSchema }),
]);

const CARD_TEXT_LIMIT = 500;

function isCardPath(path: string) {
  const parts = path.split("/");
  return (
    parts.length === 4 && parts[0] === "boards" && parts[2] === "cards" && path.endsWith(".md")
  );
}

function boardMarkdown(board: AtlasBoard) {
  const lines = [`# ${board.name}`];
  for (const column of board.columns) {
    lines.push("", `## ${column.title} (${column.id})`);
    for (const card of board.cards.filter((item) => item.status === column.id)) {
      lines.push(
        `- ${card.id}: ${card.title} (priority: ${card.priority}, milestone: ${card.milestone || "none"}, session: ${card.sessionId ?? "none"})`,
      );
      const description = card.description.slice(0, CARD_TEXT_LIMIT).trimEnd();
      if (description) lines.push(`  ${description.split("\n").join("\n  ")}`);
    }
  }
  return lines.join("\n");
}

async function run(
  atlas: Atlas,
  args: z.infer<typeof schema>,
  sessionId: string,
  signal: AbortSignal,
) {
  switch (args.operation) {
    case "list": {
      const catalogs = await atlas.catalogs(signal);
      return catalogs
        .map(({ tree }) =>
          [
            `## ${tree.space}`,
            ...tree.entries.map(
              (entry) =>
                `- ${[entry.path, entry.title, entry.type ?? entry.kind, entry.status].filter(Boolean).join(" | ")}`,
            ),
          ].join("\n"),
        )
        .join("\n\n");
    }
    case "search": {
      const hits = await atlas.search(args.query, signal, args.space, args.limit);
      return (
        hits
          .map((hit) => `- ${hit.space} ${hit.path}:${hit.line} (${hit.title}) ${hit.excerpt}`)
          .join("\n") || "No matches."
      );
    }
    case "read": {
      const target = atlas.space(args.space);
      if (isCardPath(args.path))
        return readFile(checkedPath(target.root, args.path), { encoding: "utf8", signal });
      const { entries } = await target.catalog(signal);
      if (entries.some((entry) => entry.path === args.path && entry.kind === "board"))
        return boardMarkdown(await target.board(args.path, signal));
      return (await target.read(args.path, signal)).text;
    }
    case "write": {
      const result = await atlas
        .space(args.space)
        .agentWrite(args.path, args.text, sessionId, args.summary, signal);
      return result.proposal
        ? `The user will review proposal ${result.proposal.id} for ${args.path}.`
        : `Saved ${args.path} at revision ${result.revision}.`;
    }
    case "card": {
      const result = await atlas
        .space(args.space)
        .card(args.board, AgentCardSchema.parse(args), signal, sessionId);
      return `Saved card ${result.id} at revision ${result.revision}.`;
    }
  }
}

export function atlasTool(atlas?: Atlas) {
  return defineTool({
    name: "atlas",
    description: description.trim(),
    schema,
    mutating: true,
    timeoutMs: () => 60_000,
    provenance: (args) => ({
      source: "file",
      ref: "path" in args ? args.path : "board" in args ? args.board : "Atlas",
    }),
    async execute(args, context) {
      const storage =
        atlas ?? new Atlas(context.cwd, productEnv("PROJECTLESS") === "1" ? null : context.cwd);
      const output = await run(
        storage,
        args,
        context.approvalSessionId ?? context.sessionId,
        context.signal,
      );
      return { ok: true, output };
    },
  });
}
