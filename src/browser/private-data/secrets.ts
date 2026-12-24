import { isWordChar } from "../../../shared/browser-placeholders";
import { registerRedactionSecret } from "../../util/redact";
import { mapStrings } from "./walk";

/**
 * Passwords and one-time codes this process has used. Nothing that goes to any model may carry
 * them, in any of the forms a page or a tool could echo them.
 */

export type SecretKind = "password" | "code";

/** A shorter value would blank ordinary words. */
const SHORTEST = 4;

interface Form {
  token: string;
  /** A code is only digits: inside a longer number it is something else. */
  whole: boolean;
}

const forms = new Map<string, Form>();
let longestFirst: [string, Form][] | undefined;

/** Fewer characters could be part of any other data. */
const SHORTEST_INNER = 6;

/**
 * The characters that stay the same wherever the value stands inside longer base64, such as
 * `user:password` in a Basic authorization header: one text for each of the three alignments.
 */
function insideBase64(bytes: Buffer): string[] {
  return [0, 1, 2]
    .map((shift) =>
      Buffer.concat([Buffer.alloc(shift), bytes])
        .toString("base64")
        .slice(Math.ceil((shift * 8) / 6), Math.floor(((shift + bytes.length) * 8) / 6)),
    )
    .filter((text) => text.length >= SHORTEST_INNER)
    .flatMap((text) => [text, text.replaceAll("+", "-").replaceAll("/", "_")]);
}

/** Every way one password shows up in what a page or a tool returns. */
export function encodings(value: string): string[] {
  const json = JSON.stringify(value).slice(1, -1);
  const bytes = Buffer.from(value);
  const base64 = bytes.toString("base64");
  return [
    value,
    json,
    // Inside JSON that is itself a string of the request.
    JSON.stringify(json).slice(1, -1),
    encodeURIComponent(value),
    new URLSearchParams({ v: value }).toString().slice(2),
    base64,
    base64.replaceAll("=", ""),
    bytes.toString("base64url"),
    ...insideBase64(bytes),
  ];
}

export function rememberSecret(site: string, value: string, kind: SecretKind = "password"): void {
  if (value.length < SHORTEST || forms.has(value)) return;
  const form = { token: `[[${kind}:${site}]]`, whole: kind === "code" };
  for (const text of kind === "code" ? [value] : encodings(value))
    if (!forms.has(text)) forms.set(text, form);
  longestFirst = undefined;
  // Kept out of logs too, for as long as the process lives.
  registerRedactionSecret(value);
}

function replace(text: string, needle: string, { token, whole }: Form): string {
  let at = text.indexOf(needle);
  if (at < 0) return text;
  let out = "";
  let from = 0;
  for (; at >= 0; at = text.indexOf(needle, at + 1)) {
    if (at < from) continue;
    const end = at + needle.length;
    if (whole && (isWordChar(text[at - 1]) || isWordChar(text[end]))) continue;
    out += text.slice(from, at) + token;
    from = end;
  }
  return out + text.slice(from);
}

export function hideSecretText(text: string): string {
  longestFirst ??= [...forms].sort(([a], [b]) => b.length - a.length);
  return longestFirst.reduce((out, [needle, form]) => replace(out, needle, form), text);
}

/** For results and for the final body of every model request; free until a secret is used. */
export function hideSecrets<T>(value: T): T {
  return forms.size === 0 ? value : mapStrings(value, hideSecretText);
}
