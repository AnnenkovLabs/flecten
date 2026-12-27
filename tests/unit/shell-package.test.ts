import { expect, test } from "bun:test";
import { readFile } from "node:fs/promises";
import { basename, extname, join } from "node:path";

const root = join(import.meta.dir, "../..");
const config = Bun.YAML.parse(await readFile(join(root, "electron-builder.yml"), "utf8")) as {
  files: (string | { from: string; filter?: string[] })[];
};
const packed = config.files.flatMap((entry) =>
  typeof entry === "object" && entry.from === "shared" ? (entry.filter ?? []) : [],
);

/** Every file of `shared` that this file loads, and those that they load. */
async function shared(path: string, seen: Set<string>): Promise<Set<string>> {
  const loader = extname(path) === ".ts" ? "ts" : "js";
  const code = await readFile(path, "utf8");
  for (const { path: name } of new Bun.Transpiler({ loader }).scanImports(code)) {
    const file = join(path, "..", name);
    if (!name.startsWith(".") || join(file, "..") !== join(root, "shared") || seen.has(file))
      continue;
    seen.add(file);
    await shared(file, seen);
  }
  return seen;
}

// Run from the sources the shell finds every file; an installed app without one does not start.
test("the installer carries every shared file that the shell loads", async () => {
  const loaded = new Set<string>();
  for await (const name of new Bun.Glob("*.{mjs,cjs,ts}").scan(join(root, "shell")))
    if (!name.endsWith(".d.ts") && !name.endsWith(".d.mts"))
      await shared(join(root, "shell", name), loaded);
  const names = [...loaded].map((path) => basename(path));
  expect(names).toContain("remote.ts");
  const missing = names.filter(
    (name) => !packed.some((pattern) => new Bun.Glob(pattern).match(name)),
  );
  expect(missing).toEqual([]);
});
