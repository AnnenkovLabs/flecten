import type { Token, Tokens } from "marked";

/**
 * GitHub's own short references in the text of a pull request or comment: `#12`, `owner/repo#12`,
 * `GH-12`, a commit and `@user`. The grammar is GitHub's, as T3 Code writes it down in
 * `packages/source-control-github/src/shared/referenceAutolinks.ts` (MIT, THIRD_PARTY_NOTICES.md).
 */
const SHA = 7;
const SHA_LONGEST = 40;

interface Found {
  start: number;
  end: number;
  label: string;
  path: string;
}

type Reference = { end: number } & (
  | { kind: "issue"; repo: string; number: string }
  | { kind: "commit"; repo: string; sha: string }
  | { kind: "user"; user: string }
);

type Chars = (char: string) => boolean;

const digit: Chars = (char) => char >= "0" && char <= "9";
// The long s and the Kelvin sign fold to `s` and `k`, so they count as letters.
const letter: Chars = (char) =>
  (char >= "a" && char <= "z") ||
  (char >= "A" && char <= "Z") ||
  char === "\u017f" ||
  char === "\u212a";
const alnum: Chars = (char) => letter(char) || digit(char);
const word: Chars = (char) => alnum(char) || char === "_";
const owned: Chars = (char) => word(char) || char === "-";
const named: Chars = (char) => owned(char) || char === ".";
const dashed: Chars = (char) => alnum(char) || char === "-";
const hex: Chars = (char) =>
  digit(char) || (char >= "a" && char <= "f") || (char >= "A" && char <= "F");

/** Where the run of characters that starts at `at` ends. */
function run(text: string, at: number, chars: Chars) {
  let end = at;
  while (chars(text.charAt(end))) end += 1;
  return end;
}

/** A repository written before `#` or `@`: `owner/name` or a single word. Where the sign stands. */
function repositoryEnd(text: string, at: number, sign: "#" | "@") {
  const first = run(text, at, named);
  if (first > at && text[first] === "/") {
    const second = run(text, first + 1, named);
    if (second > first + 1 && text[second] === sign) return second;
  }
  const single = run(text, at, owned);
  return single > at && text[single] === sign ? single : -1;
}

/** Where an issue number that starts at `at` ends. */
function numberEnd(text: string, at: number) {
  const end = run(text, at, digit);
  return end > at && text[at] !== "0" && !word(text.charAt(end)) ? end : -1;
}

/** Where a commit id that starts at `at` ends: not the head of a path, a range or a longer word. */
function shaEnd(text: string, at: number) {
  const end = run(text, at, hex);
  const next = text.charAt(end);
  if (end - at < SHA || end - at > SHA_LONGEST) return -1;
  if (word(next) || (next && "/\\@-".includes(next))) return -1;
  const dots = run(text, end, (char) => char === ".") - end;
  return dots >= 1 && dots <= 3 && word(text.charAt(end + dots)) ? -1 : end;
}

/** Where `user` or `org/team` after `@` ends, taking the longest name that does not cut a word. */
function userEnd(text: string, at: number) {
  if (!alnum(text.charAt(at))) return -1;
  for (let end = run(text, at, dashed); end > at; end -= 1) {
    if (!alnum(text.charAt(end - 1))) continue;
    if (text[end] === "/" && alnum(text.charAt(end + 1)))
      for (let team = run(text, end + 1, dashed); team > end + 1; team -= 1)
        if (!word(text.charAt(team))) return team;
    if (!word(text.charAt(end))) return end;
  }
  return -1;
}

/** The reference that starts exactly at `at`, if one does. */
function referenceAt(text: string, at: number): Reference | undefined {
  const before = text.charAt(at - 1);
  if (before && (named(before) || before === "/" || before === "\\")) return;

  const hash = text[at] === "#" ? at : repositoryEnd(text, at, "#");
  if (hash >= 0) {
    const end = numberEnd(text, hash + 1);
    if (end >= 0)
      return { kind: "issue", end, repo: text.slice(at, hash), number: text.slice(hash + 1, end) };
  }

  const sign = repositoryEnd(text, at, "@");
  if (sign >= 0) {
    const end = shaEnd(text, sign + 1);
    if (end >= 0)
      return { kind: "commit", end, repo: text.slice(at, sign), sha: text.slice(sign + 1, end) };
  }
  if (before !== "#") {
    const end = shaEnd(text, at);
    if (end >= 0) return { kind: "commit", end, repo: "", sha: text.slice(at, end) };
  }

  if (text[at] === "@") {
    const end = userEnd(text, at + 1);
    if (end >= 0) return { kind: "user", end, user: text.slice(at + 1, end) };
  }

  if (text.slice(at, at + 3).toUpperCase() === "GH-") {
    const end = numberEnd(text, at + 3);
    if (end >= 0) return { kind: "issue", end, repo: "", number: text.slice(at + 3, end) };
  }
}

function find(text: string, repo: string): Found[] {
  const [owner, name] = repo.split("/");
  const full = (written: string) =>
    !written ? repo : written.includes("/") ? written : `${written}/${name}`;
  const found: Found[] = [];
  let start = 0;
  while (start < text.length) {
    const reference = referenceAt(text, start);
    if (!reference) {
      start += 1;
      continue;
    }
    const at = { start, end: reference.end };
    const label = text.slice(start, reference.end);
    start = reference.end;
    if (reference.kind === "issue") {
      found.push({ ...at, label, path: `${full(reference.repo)}/issues/${reference.number}` });
    } else if (reference.kind === "commit") {
      const { sha, repo: written } = reference;
      // A run of digits is a number far more often than a commit.
      if ([...sha].every(digit)) continue;
      const short = `${written ? `${written}@` : ""}${sha.slice(0, SHA)}`;
      found.push({ ...at, label: short, path: `${full(written)}/commit/${sha}` });
    } else {
      // `@pytest.mark` and `@angular/*` name nobody.
      const after = text.slice(at.end, at.end + 2);
      if (!owner || after.startsWith("/") || (after[0] === "." && after[1]?.trim())) continue;
      const [organization, team] = reference.user.split("/");
      const path = team ? `orgs/${organization}/teams/${team}` : reference.user;
      found.push({ ...at, label, path });
    }
  }
  return found;
}

/** Replaces the references in a parsed text by links to the repository's site. */
export function linkReferences(tokens: Token[], site: string, repo: string): Token[] {
  return tokens.flatMap((token): Token[] => {
    if (["link", "image", "code", "codespan", "html"].includes(token.type)) return [token];
    if (token.type === "list") {
      for (const item of (token as Tokens.List).items)
        item.tokens = linkReferences(item.tokens, site, repo);
      return [token];
    }
    if (token.type === "table") {
      const { header, rows } = token as Tokens.Table;
      for (const cell of [header, ...rows].flat())
        cell.tokens = linkReferences(cell.tokens, site, repo);
      return [token];
    }
    if ("tokens" in token && token.tokens) {
      token.tokens = linkReferences(token.tokens, site, repo);
      return [token];
    }
    if (token.type !== "text") return [token];
    const parts: Token[] = [];
    const say = (text: string) => {
      if (text) parts.push({ type: "text", raw: text, text, escaped: false });
    };
    let at = 0;
    for (const { start, end, label, path } of find(token.text, repo)) {
      say(token.text.slice(at, start));
      const words: Tokens.Text = { type: "text", raw: label, text: label, escaped: false };
      const href = `https://${site}/${path}`;
      parts.push({ type: "link", raw: label, href, text: label, tokens: [words], reference: true });
      at = end;
    }
    if (!parts.length) return [token];
    say(token.text.slice(at));
    return parts;
  });
}
