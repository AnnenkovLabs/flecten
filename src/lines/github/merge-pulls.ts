import { mergeMethods } from "./merge-methods";
import type { WriteArgs } from "./write";
import { pullOf, send, type Writing } from "./writing";

/**
 * Merges one or several pull requests after one approval that lists them all. Each merge is bound to
 * the commit named on the card, so a branch that moved in the meantime stays unmerged.
 */
export async function merge(w: Writing, numbers: number[], wanted?: WriteArgs["method"]) {
  const { repo } = w;
  const { allowed, usual } = await mergeMethods(w.gh, repo);
  const method = wanted ?? usual;
  if (!allowed.includes(method))
    throw new Error(`${repo} allows ${allowed.join(", ")} merges, not ${method}.`);
  const pulls = [];
  for (const number of new Set(numbers)) {
    const pull = await pullOf(w, number);
    if (pull.state !== "open" || pull.draft)
      throw new Error(`#${number} is ${pull.draft ? "a draft" : pull.state}; it cannot be merged.`);
    pulls.push(pull);
  }
  await w.ask(
    "merge",
    [
      `Merge into ${repo} (${method}):`,
      ...pulls.map(
        (p) =>
          `- #${p.number} ${p.title} (${p.user?.login ?? "unknown"}, ${p.head.sha.slice(0, 7)}) into ${p.base.ref}`,
      ),
    ].join("\n"),
  );
  const done = [];
  for (const pull of pulls)
    done.push(
      await send(w, "PUT", `/pulls/${pull.number}/merge`, {
        sha: pull.head.sha,
        merge_method: method,
      }).then(
        () => `Merged #${pull.number}.`,
        (error: Error) => `Not merged #${pull.number}: ${error.message}`,
      ),
    );
  return done.join("\n");
}
