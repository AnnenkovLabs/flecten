import { afterEach, expect, test } from "bun:test";
import { mkdtemp, readdir, realpath, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { addProject } from "../../shared/project-index.cjs";
import { savedProjectList } from "../../src/app/project-list";

const made: string[] = [];
afterEach(async () => {
  for (const path of made.splice(0)) await rm(path, { recursive: true, force: true });
});
const folder = async (name: string) => {
  const path = await realpath(await mkdtemp(join(tmpdir(), `flecten-${name}-`)));
  made.push(path);
  return path;
};

test("listing folders that were never opened leaves them as they are", async () => {
  const [profile, project] = [await folder("list-profile"), await folder("list-project")];
  addProject(profile, project);
  const listed = await savedProjectList(profile, { linesEnabled: false });
  expect(listed.map(({ path, sessions }) => ({ path, sessions }))).toEqual([
    { path: project, sessions: [] },
    { path: join(profile, "projectless"), sessions: [] },
  ]);
  expect(await readdir(project)).toEqual([]);
  expect(await readdir(profile)).not.toContain("projectless");
});
