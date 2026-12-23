import { readFile } from "node:fs/promises";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";

const DEPTH = 5;
const LIMIT = 200;
const PATTERN = ["*", "?", "!"];

/** Names a person may type after `ssh`, from the `Host` lines of their own configuration. */
export async function sshHosts(path = join(homedir(), ".ssh/config")): Promise<string[]> {
  const names = new Set<string>();
  await read(path, dirname(path), 0, names);
  return [...names].slice(0, LIMIT);
}

async function read(path: string, base: string, depth: number, names: Set<string>): Promise<void> {
  // These are only suggestions: a file that cannot be read adds none.
  const text = await readFile(path, "utf8").catch(() => "");
  for (const line of text.split("\n")) {
    // shortcut: a quoted path with spaces is split; parse the quotes if someone needs one.
    const [keyword = "", ...words] = line
      .replaceAll("\t", " ")
      .replace("=", " ")
      .split(" ")
      .map((word) => word.replaceAll('"', "").trim())
      .filter(Boolean);
    const comment = words.findIndex((word) => word.startsWith("#"));
    const values = comment < 0 ? words : words.slice(0, comment);
    const key = keyword.toLowerCase();
    if (key === "host") {
      for (const name of values) if (!PATTERN.some((mark) => name.includes(mark))) names.add(name);
    } else if (key === "include" && depth < DEPTH) {
      for (const value of values)
        for (const file of await included(value, base)) await read(file, base, depth + 1, names);
    }
  }
}

async function included(value: string, base: string): Promise<string[]> {
  const path = resolve(base, value.startsWith("~/") ? join(homedir(), value.slice(2)) : value);
  if (!["*", "?", "["].some((mark) => path.includes(mark))) return [path];
  const files: string[] = [];
  try {
    for await (const file of new Bun.Glob(path).scan({ absolute: true, followSymlinks: true }))
      files.push(file);
  } catch {
    // A folder of the pattern does not exist.
  }
  return files.sort();
}
