import { z } from "zod";
import description from "../../../prompts/agent-tools/notebook_edit.md" with { type: "text" };

export const notebookEditSchema = z.strictObject({
  path: z.string().min(1).max(4096),
  cellId: z.string().min(1).max(128).optional().describe("Cell id shown by read."),
  cellNumber: z
    .number()
    .int()
    .min(0)
    .optional()
    .describe("Cell number shown by read, for a cell without an id. 0 with insert: first."),
  mode: z.enum(["replace", "insert", "delete"]),
  cellType: z.enum(["code", "markdown", "raw"]).optional(),
  source: z.string().optional().describe("The whole new text of the cell."),
});
export type NotebookEditArgs = z.infer<typeof notebookEditSchema>;

export const notebookEditSpec = {
  name: "notebook_edit",
  description,
  schema: notebookEditSchema,
};
