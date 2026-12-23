import { expect, test } from "bun:test";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { runNotebookEdit } from "../../src/tools/notebook/run";
import { formatJupyterNotebook } from "../../src/tools/read/formats";
import type { ToolContext } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";

const notebook = {
  cells: [
    {
      cell_type: "code",
      id: "aaaa1111",
      metadata: { tags: ["keep"] },
      execution_count: 3,
      outputs: [{ output_type: "stream", name: "stdout", text: ["1\n"] }],
      source: ["print(1)"],
    },
  ],
  metadata: { kernelspec: { name: "python3" } },
  nbformat: 4,
  nbformat_minor: 5,
};

test("notebook cells change only after a read, and keep what the edit did not touch", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-notebook-"));
  const path = join(cwd, "a.ipynb");
  const raw = `${JSON.stringify(notebook, null, 1)}\n`;
  await writeFile(path, raw);
  const context = {
    cwd,
    reads: new ReadTracker(),
    signal: new AbortController().signal,
    sessionId: "s_1",
  } as unknown as ToolContext;
  const stored = async () => JSON.parse(await readFile(path, "utf8"));
  const change = { path: "a.ipynb", cellId: "aaaa1111", mode: "replace", source: "x = 2\nx" };

  const unread = await runNotebookEdit(change as never, context);
  expect(unread.error).toContain("Read a.ipynb");

  expect(formatJupyterNotebook(raw)).toContain("Cell 1 (code [3], id: aaaa1111)");
  context.reads.record(path, raw);
  expect((await runNotebookEdit(change as never, context)).ok).toBe(true);
  const replaced = await stored();
  expect(replaced.cells[0]).toEqual({
    ...notebook.cells[0],
    execution_count: null,
    outputs: [],
    source: ["x = 2\n", "x"],
  });
  expect(replaced.metadata).toEqual(notebook.metadata);

  await runNotebookEdit(
    { path: "a.ipynb", cellNumber: 0, mode: "insert", cellType: "markdown", source: "# Title" },
    context,
  );
  const inserted = await stored();
  expect(inserted.cells[0]).toMatchObject({ cell_type: "markdown", source: ["# Title"] });
  expect(inserted.cells[0].id).toHaveLength(8);
  expect(inserted.cells[0]).not.toHaveProperty("outputs");

  await runNotebookEdit({ path: "a.ipynb", cellNumber: 2, mode: "delete" }, context);
  expect((await stored()).cells).toHaveLength(1);
  await rm(cwd, { recursive: true, force: true });
});
