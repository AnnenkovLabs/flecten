import { afterEach, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { readProjectIndex } from "../../shared/project-index.cjs";

const dirs: string[] = [];
afterEach(async () => {
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

async function tempDir(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "flecten-worker2-store-"));
  dirs.push(dir);
  return dir;
}

describe("B5 & D6: resilient project index, checkpoint listing, and crash recovery", () => {
  test("readProjectIndex skips malformed/relative entries while keeping valid ones and throwing on corrupt JSON", async () => {
    const dir = await tempDir();
    const validPath = join(dir, "valid-project");
    await mkdir(validPath);
    await writeFile(
      join(dir, "projects.json"),
      JSON.stringify({
        version: 1,
        selected: "relative/selected",
        projects: [
          { path: validPath, name: "valid", trust: "trusted" },
          { path: "relative/path", name: "bad-rel", trust: "trusted" },
          { path: 123, name: null },
        ],
      }),
    );
    expect(readProjectIndex(dir)).toEqual({
      version: 1,
      selected: null,
      projects: [{ path: validPath, name: "valid", trust: "trusted" }],
    });

    await writeFile(join(dir, "projects.json"), "{not-valid-json");
    expect(() => readProjectIndex(dir)).toThrow("Cannot read the project index");
  });
});
