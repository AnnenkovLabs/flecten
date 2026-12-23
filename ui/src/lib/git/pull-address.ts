import type { GitStatus, Pull } from "../../../../shared/git";
import { pullState } from "./presentation";

function isNumber(text: string | undefined): text is string {
  return !!text && [...text].every((char) => char >= "0" && char <= "9");
}

/** The number of this repository's pull request that an address leads to; `whole` for its main page only. */
export function pullNumber(
  status: Pick<GitStatus, "remote"> | null,
  href: string,
  whole = false,
): number | null {
  const url = URL.parse(href);
  const remote = status?.remote;
  if (!url || !remote || url.host.toLowerCase() !== remote.host.toLowerCase()) return null;
  const [owner, name, page, number, ...rest] = url.pathname.split("/").filter(Boolean);
  if (`${owner}/${name}`.toLowerCase() !== remote.repo.toLowerCase()) return null;
  if (page !== "pull" || !isNumber(number) || (whole && (rest.length || url.hash))) return null;
  return Number(number) || null;
}

/** A pull request in the lines of a tooltip. */
export function pullGlance(pull: Pull): string {
  const facts = [pullState(pull).label, pull.author, `+${pull.insertions} −${pull.deletions}`];
  return `#${pull.number} ${pull.title}\n${facts.join(" · ")}\n${pull.url}`;
}
