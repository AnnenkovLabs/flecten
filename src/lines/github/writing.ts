import type { GitHub } from "./github";
import { explain } from "./permissions";
import { Pull } from "./schemas";

export interface Writing {
  gh: GitHub;
  repo: string;
  signal: AbortSignal;
  /** The turn traces back to the person, so routine work needs no card. */
  personal: (number?: number) => boolean;
  ask: (what: string, target: string) => Promise<void>;
}

export const need = <T>(value: T | undefined, name: string): T => {
  if (value === undefined || value === "") throw new Error(`Give ${name}.`);
  return value;
};

/** Names every missing field at once: `push needs project and sandboxId.` A list means one of them. */
export function requireFields(operation: string, args: object, fields: (string | string[])[]) {
  const given: Record<string, unknown> = { ...args };
  const missing = fields
    .map((field) => [field].flat())
    .filter((names) => names.every((name) => given[name] === undefined || given[name] === ""))
    .map((names) => names.join(" or "));
  if (missing.length)
    throw new Error(`${operation} needs ${new Intl.ListFormat("en").format(missing)}.`);
}

/** Sends one change and leaves the answer unread: some endpoints answer with nothing. */
export async function send(w: Writing, method: string, path: string, body?: unknown) {
  const token = await w.gh.app.repoToken(w.repo, w.signal);
  await w.gh.app.api
    .send(method, `/repos/${w.repo}${path}`, token, "text", { body, signal: w.signal })
    .catch((error) => {
      throw explain(w.gh, w.repo, error);
    });
}

export async function pullOf(w: Writing, number: number) {
  const { data } = await w.gh.get(w.repo, `/repos/${w.repo}/pulls/${number}`, Pull);
  if (!data) throw new Error(`There is no pull request #${number}.`);
  return data;
}
