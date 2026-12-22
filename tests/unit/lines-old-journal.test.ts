import { expect, test } from "bun:test";
import { mkdtemp, readFile, rm, stat, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { z } from "zod";
import { LinesSayResultSchema } from "../../shared/lines";
import { Files } from "../../src/lines/files";

test("a journal row held for a reason that no longer exists still loads", async () => {
  const root = await mkdtemp(join(tmpdir(), "flecten-journal-"));
  try {
    const rows = ["check_in_limit", "away"].map((held) =>
      JSON.stringify({ delivered: false, proactive: true, held }),
    );
    await writeFile(join(root, "journal.jsonl"), `${rows.join("\n")}\n`);
    const loaded = new Files(root).rows("journal.jsonl", LinesSayResultSchema);
    expect(loaded.map((row) => row.held)).toEqual([undefined, "away"]);
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});

test("the journal is appended to, the last row of an id wins, and a cut-off line is dropped", async () => {
  const root = await mkdtemp(join(tmpdir(), "flecten-journal-"));
  const Row = z.object({ id: z.string(), text: z.string() });
  const path = join(root, "journal.jsonl");
  const line = (id: string, text: string) => `${JSON.stringify({ id, text })}\n`;
  try {
    await writeFile(path, `${line("a", "one")}${line("b", "two")}`);
    const files = new Files(root);
    const rows = files.keyed("journal.jsonl", Row);
    const before = (await stat(path)).ino;
    const first = rows[0];
    if (first) first.text = "edited";
    rows.push({ id: "c", text: "three" });
    await files.update("journal.jsonl", rows);
    await files.update("journal.jsonl", rows);
    const appended = `${line("a", "one")}${line("b", "two")}${line("a", "edited")}${line("c", "three")}`;
    expect(await readFile(path, "utf8")).toBe(appended);
    expect((await stat(path)).ino).toBe(before);

    await writeFile(path, `${appended}{"id":"d","te`);
    const restarted = new Files(root);
    const loaded = restarted.keyed("journal.jsonl", Row);
    expect(loaded.map((row) => row.text)).toEqual(["edited", "two", "three"]);
    loaded.push({ id: "d", text: "four" });
    await restarted.update("journal.jsonl", loaded);
    expect(await readFile(path, "utf8")).toBe(
      `${line("a", "edited")}${line("b", "two")}${line("c", "three")}${line("d", "four")}`,
    );
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});
