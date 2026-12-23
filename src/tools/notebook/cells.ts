import { z } from "zod";
import type { NotebookEditArgs } from "./schema";

const CellSchema = z.looseObject({
  cell_type: z.string(),
  source: z.union([z.string(), z.array(z.string())]),
  id: z.string().optional(),
});
const NotebookSchema = z.looseObject({
  cells: z.array(CellSchema),
  nbformat: z.number().int(),
  nbformat_minor: z.number().int().optional(),
});
type Cell = z.infer<typeof CellSchema>;

export interface NotebookChange {
  text: string;
  summary: string;
}

/** Jupyter stores a cell as its lines, each keeping its newline. */
function asLines(source: string): string[] {
  const parts = source.split("\n");
  return parts
    .map((line, index) => (index < parts.length - 1 ? `${line}\n` : line))
    .filter((line) => line.length > 0);
}

const joined = (source: string | string[]) =>
  typeof source === "string" ? source : source.join("");

/** Code cells carry outputs and others may not, whatever the cell was before. */
function shape(cell: Cell): void {
  if (cell.cell_type === "code") {
    cell.outputs = [];
    cell.execution_count = null;
    delete cell.attachments;
    return;
  }
  delete cell.outputs;
  delete cell.execution_count;
}

function find(cells: Cell[], args: NotebookEditArgs): number | undefined {
  if (args.cellId !== undefined) {
    const index = cells.findIndex((cell) => cell.id === args.cellId);
    if (index < 0) throw new Error(`No cell has id ${args.cellId}. Read the notebook again.`);
    return index;
  }
  if (args.cellNumber === undefined) return undefined;
  if (args.cellNumber === 0 && args.mode === "insert") return -1;
  if (args.cellNumber < 1 || args.cellNumber > cells.length)
    throw new Error(`There is no cell ${args.cellNumber}: the notebook has ${cells.length}.`);
  return args.cellNumber - 1;
}

function newId(cells: readonly Cell[]): string {
  for (;;) {
    const id = crypto.randomUUID().slice(0, 8);
    if (!cells.some((cell) => cell.id === id)) return id;
  }
}

function named(cell: Cell, index: number): string {
  return `cell ${index + 1} (${cell.cell_type}${cell.id ? `, id ${cell.id}` : ""})`;
}

/** The notebook text with one cell changed; metadata, key order and layout stay as they were. */
export function changeNotebook(raw: string, args: NotebookEditArgs): NotebookChange {
  if (args.cellId !== undefined && args.cellNumber !== undefined)
    throw new Error("Give cellId or cellNumber, not both.");
  const notebook: unknown = JSON.parse(raw);
  const parsed = NotebookSchema.safeParse(notebook);
  if (!parsed.success || parsed.data.nbformat < 4)
    throw new Error("This is not a Jupyter notebook of format 4 or later.");
  // The parsed copy would reorder keys, so the change is made to what was read.
  const document = notebook as z.infer<typeof NotebookSchema>;
  const cells = document.cells;
  const index = find(cells, args);
  let summary: string;
  if (args.mode === "insert") {
    if (args.source === undefined) throw new Error("insert needs source.");
    const at = index === undefined ? cells.length : index + 1;
    const hasIds = document.nbformat > 4 || (document.nbformat_minor ?? 0) >= 5;
    const cell: Cell = {
      cell_type: args.cellType ?? "code",
      ...(hasIds ? { id: newId(cells) } : {}),
      metadata: {},
      source: asLines(args.source),
    };
    shape(cell);
    cells.splice(at, 0, cell);
    summary = `Inserted ${named(cell, at)}.`;
  } else {
    const cell = index === undefined ? undefined : cells[index];
    if (!cell || index === undefined)
      throw new Error(`${args.mode} needs cellId or cellNumber, as read shows them.`);
    if (args.mode === "delete") {
      cells.splice(index, 1);
      summary = `Deleted ${named(cell, index)}.`;
    } else {
      if (args.source === undefined) throw new Error("replace needs source.");
      const type = args.cellType ?? cell.cell_type;
      if (joined(cell.source) === args.source && type === cell.cell_type)
        throw new Error("The edit leaves the cell unchanged.");
      const ran = Array.isArray(cell.outputs) && cell.outputs.length > 0;
      cell.source = typeof cell.source === "string" ? args.source : asLines(args.source);
      cell.cell_type = type;
      shape(cell);
      summary = `Replaced ${named(cell, index)}.${ran ? " Its old outputs are cleared." : ""}`;
    }
  }
  // ponytail: a number written as 1.0 in metadata or outputs comes back as 1. Splice the cell
  // into the original text if a diff like that ever matters.
  const second = raw.slice(raw.indexOf("\n") + 1);
  const indent = raw.includes("\n")
    ? second.slice(0, second.length - second.trimStart().length)
    : "";
  let text = JSON.stringify(document, null, indent) + (raw.endsWith("\n") ? "\n" : "");
  if (raw.includes("\r\n")) text = text.replaceAll("\n", "\r\n");
  return { text, summary };
}
