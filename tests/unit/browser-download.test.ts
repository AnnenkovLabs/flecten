import { expect, test } from "bun:test";
import { mkdtemp, readdir } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { freePath } from "../../js/browser/tab";

test("a download never takes the name of a file that is there", async () => {
  const folder = await mkdtemp(join(tmpdir(), "flecten-download-"));
  for (let i = 0; i < 3; i++) await freePath(folder, "report.csv");
  expect((await readdir(folder)).sort()).toEqual([
    "report (2).csv",
    "report (3).csv",
    "report.csv",
  ]);
});
