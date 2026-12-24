import { expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { watchSpace } from "../../src/atlas/watch";
import { watchPath } from "../../src/util/watch-path";

test("a path the system cannot follow leaves the caller working without a watch", async () => {
  const root = await mkdtemp(join(tmpdir(), "flecten-watch-"));
  expect(watchPath(join(root, "missing"), {}, () => {})).toBeUndefined();
  const seen: string[][] = [];
  const space = watchSpace(
    join(root, "atlas"),
    "project",
    () => {},
    (_space, paths) => seen.push(paths),
  );
  space.changed("page.md");
  await Bun.sleep(300);
  expect(seen).toEqual([["page.md"]]);
  space.close();
  await rm(root, { recursive: true });
});
