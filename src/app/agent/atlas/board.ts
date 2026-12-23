import { z } from "zod";
import description from "../../../../prompts/agent-tools/atlas_edit_board.md" with { type: "text" };
import {
  AtlasBoardSchema,
  type AtlasColumn,
  AtlasColumnSchema,
  AtlasPathSchema,
  AtlasTreeSchema,
} from "../../../../shared/atlas";
import { defineTool, type Tool } from "../../../tools/types";
import type { CommandType } from "../../server-handlers";
import type { Reply } from "../../server-session-handlers";
import { defaultSpace, type spaceArgument } from "./space";

/** The columns a new board gets in the interface. */
const DEFAULT_COLUMNS: AtlasColumn[] = [
  { id: "backlog", title: "Backlog", role: "backlog" },
  { id: "in-progress", title: "In Progress", role: "active" },
  { id: "review", title: "Review", role: "review" },
  { id: "done", title: "Done", role: "done" },
];

const column = z.strictObject({
  id: AtlasColumnSchema.shape.id.describe("Keep the id of an existing column to keep its cards."),
  title: AtlasColumnSchema.shape.title,
  role: AtlasColumnSchema.shape.role.unwrap().optional(),
});

export function boardTool(
  run: (type: CommandType, args: Record<string, unknown>) => Promise<Reply>,
  shared: {
    writes: {
      group: string;
      roles: readonly ("talker" | "worker")[];
      loading: "rare";
      mutating: boolean;
      permission: () => "write";
    };
    space: typeof spaceArgument;
  },
): Tool {
  return defineTool({
    ...shared.writes,
    name: "atlas_edit_board",
    description: description.trim(),
    schema: z.strictObject({
      space: shared.space,
      path: AtlasPathSchema.describe("Board folder, such as boards/release."),
      title: z.string().min(1).max(80).optional(),
      columns: z
        .array(column)
        .min(1)
        .max(20)
        .optional()
        .describe("All columns in order. Omit to keep them, or to get the usual four."),
    }),
    async execute(args) {
      const name = args.space ?? defaultSpace();
      const tree = AtlasTreeSchema.parse(await run("atlas.tree", { space: name }));
      const exists = tree.entries.some(
        (entry) => entry.path === args.path && entry.kind === "board",
      );
      const board = exists
        ? AtlasBoardSchema.parse(await run("atlas.board.get", { space: name, path: args.path }))
        : undefined;
      if (!board && !args.path.startsWith("boards/"))
        throw new Error("A board lives at boards/<name>.");
      const columns =
        args.columns?.map((next) => ({
          ...next,
          role: next.role ?? board?.columns.find((old) => old.id === next.id)?.role ?? "custom",
        })) ??
        board?.columns ??
        DEFAULT_COLUMNS;
      const ids = new Set(columns.map((item) => item.id));
      if (ids.size !== columns.length) throw new Error("Every column needs its own id.");
      const dropped = new Set(
        board?.columns.filter((old) => !ids.has(old.id)).map((old) => old.id),
      );
      const stranded = board?.cards.filter((card) => dropped.has(card.status)) ?? [];
      if (stranded.length)
        throw new Error(
          `These cards are in columns you left out: ${stranded.map((card) => `${card.id} "${card.title}" (${card.status})`).join(", ")}. Keep those columns, or first move the cards with the atlas card operation.`,
        );
      const slug = args.path.slice("boards/".length);
      const now = new Date().toISOString();
      const title = args.title ?? board?.name ?? slug;
      await run("atlas.board.save", {
        space: name,
        path: args.path,
        board: {
          id: board?.id ?? slug,
          name: title,
          ...(board?.icon ? { icon: board.icon } : {}),
          columns,
          createdAt: board?.createdAt ?? now,
          updatedAt: now,
        },
      });
      return {
        ok: true,
        output: `${board ? "Updated" : "Created"} board "${title}" at ${args.path} with columns ${columns.map((item) => `${item.title} (${item.id})`).join(", ")}.`,
      };
    },
  });
}
