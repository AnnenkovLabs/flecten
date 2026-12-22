import { dirname } from "node:path";
import { readProjectIndex } from "../../../shared/project-index.cjs";
import { git } from "../../sandbox/git";
import type { Line } from "../line";
import type { LinesRuntime } from "../runtime";

/** `owner/repo` of a GitHub remote URL (https, ssh or scp form), or undefined for any other host. */
export function repoOfRemote(remote: string): string | undefined {
  const text = remote.trim();
  const scp = text.startsWith("git@github.com:") ? text.slice("git@github.com:".length) : undefined;
  const url = scp === undefined ? URL.parse(text) : undefined;
  if (url && url.hostname !== "github.com") return undefined;
  const path = scp ?? url?.pathname.slice(1) ?? "";
  const parts = (path.endsWith(".git") ? path.slice(0, -4) : path).split("/").filter(Boolean);
  const [owner, name] = parts;
  return parts.length === 2 && owner && name ? `${owner}/${name}` : undefined;
}

export async function repoOfProject(path: string) {
  const remote = await git(path, ["remote", "get-url", "origin"]);
  return remote.ok ? repoOfRemote(remote.stdout) : undefined;
}

export interface Owner {
  line: Line;
  project: string;
}

/**
 * The line that answers for each repository: the first, in the person's order, that has GitHub
 * on and a project whose `origin` is that repository. A line without a project list has them all.
 */
export async function owners(home: LinesRuntime): Promise<Map<string, Owner>> {
  const paths = readProjectIndex(dirname(home.options.cwd)).projects.map((p) => p.path);
  const remotes = new Map<string, string>();
  await Promise.all(
    paths.map(async (path) => {
      const repo = await repoOfProject(path);
      if (repo) remotes.set(path, repo);
    }),
  );
  const found = new Map<string, Owner>();
  for (const line of home.lines) {
    if (!line.book.line.github) continue;
    const { projects } = line.book.line;
    for (const [path, repo] of remotes)
      if (!found.has(repo) && (projects === null || projects.includes(path)))
        found.set(repo, { line, project: path });
  }
  return found;
}
