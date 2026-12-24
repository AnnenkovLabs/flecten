import {
  type BrowserPrivacy,
  BrowserPrivacySchema,
  type Contact,
} from "../../../shared/browser-library";
import {
  isEmail,
  isWordChar,
  type NamedLogin,
  type Placeholder,
  placeholders,
} from "../../../shared/browser-placeholders";
import { under } from "../logins/sites";
import { VaultLockedError } from "../logins/store";
import { hideSecretText, rememberSecret, type SecretKind } from "./secrets";
import { mapStrings } from "./walk";

/** What is read from the person's vault; the vault library itself fits. */
export interface PrivateSources {
  privacy: { get(): Promise<BrowserPrivacy> };
  contacts: { list(): Promise<Contact[]> };
  logins: { list(): Promise<NamedLogin[]> };
}

export interface PrivateData {
  /** A password or one-time code went into a page: no model request may carry it from now on. */
  usedSecret(site: string, value: string, kind?: SecretKind): void;
  /** A username that is not saved yet also gets a placeholder. */
  usedLogin(site: string, username: string): void;
  /** A browser result as the model may read it. `host` is the site of the page it came from. */
  hide<T>(value: T, at?: { host?: string | undefined }): Promise<T>;
  /** Tool arguments with the person's values back in; a password placeholder is refused. */
  fill<T>(value: T, at?: { host?: string | undefined }): Promise<T>;
  /** Contact placeholders that exist, for `browser_open`. */
  names(): Promise<string[]>;
}

/** Shorter values would blank ordinary words. */
const SHORTEST = 4;

/** Every `[[...]]` in a text. */
function tokens(text: string): { start: number; end: number; name: string }[] {
  const found: { start: number; end: number; name: string }[] = [];
  for (let start = text.indexOf("[["); start >= 0; start = text.indexOf("[[", start + 2)) {
    const close = text.indexOf("]]", start + 2);
    if (close < 0) break;
    found.push({ start, end: close + 2, name: text.slice(start + 2, close) });
  }
  return found;
}

/**
 * Replaces whole occurrences, case ignored, leaving placeholders that are already there. A value
 * without a token is one the model may see; it keeps a shorter one inside it (a name in an email).
 */
function hideWords(text: string, wanted: ReadonlyMap<string, string | undefined>): string {
  const lowered = text.toLowerCase();
  const folded = lowered.length === text.length ? lowered : text;
  const spans = tokens(text);
  const matches: { at: number; end: number; token: string | undefined }[] = [];
  for (const [value, token] of wanted)
    for (let at = folded.indexOf(value); at >= 0; at = folded.indexOf(value, at + 1)) {
      const end = at + value.length;
      const inside = (index: number) => isWordChar(text[index]);
      if ((inside(at - 1) && inside(at)) || (inside(end - 1) && inside(end))) continue;
      if (spans.some((span) => at < span.end && end > span.start)) continue;
      matches.push({ at, end, token });
    }
  let out = "";
  let from = 0;
  for (const { at, end, token } of matches.sort((a, b) => a.at - b.at || b.end - a.end)) {
    if (at < from) continue;
    out += text.slice(from, at) + (token ?? text.slice(at, end));
    from = end;
  }
  return out + text.slice(from);
}

function hidden({ kind, value }: Placeholder, privacy: BrowserPrivacy): boolean {
  if (kind === "username") return privacy.hideUsernames || (privacy.hideEmails && isEmail(value));
  return kind === "email" || isEmail(value) ? privacy.hideEmails : privacy.hideContacts;
}

export function openPrivateData(sources: PrivateSources): PrivateData {
  /** Kept for when the vault locks in the middle of a chat. */
  let privacy = BrowserPrivacySchema.parse({});
  let contacts: Contact[] = [];
  let logins: NamedLogin[] = [];
  const used: NamedLogin[] = [];

  async function known(): Promise<Placeholder[]> {
    try {
      [privacy, contacts, logins] = await Promise.all([
        sources.privacy.get(),
        sources.contacts.list(),
        sources.logins.list(),
      ]);
    } catch (error) {
      if (!(error instanceof VaultLockedError)) throw error;
    }
    return placeholders([...logins, ...used], contacts);
  }

  return {
    usedSecret: rememberSecret,
    usedLogin(site, username) {
      // Sorted last, so saved accounts keep their names.
      used.push({ id: String(used.length), sites: [site], username, createdAt: Number.MAX_VALUE });
    },
    async hide(value, at = {}) {
      const entries = await known();
      const wanted = new Map<string, string | undefined>();
      const own = (entry: Placeholder) =>
        Boolean(at.host && entry.site && under(at.host, entry.site));
      // Contacts come first; on a username's own site its placeholder wins.
      for (const entry of [...entries.filter(own), ...entries]) {
        const lower = entry.value.toLowerCase();
        if (lower.length >= SHORTEST && !wanted.has(lower))
          wanted.set(lower, hidden(entry, privacy) ? entry.token : undefined);
      }
      return mapStrings(value, (text) => hideWords(hideSecretText(text), wanted));
    },
    async fill(value, at = {}) {
      const byToken = new Map((await known()).map((entry) => [entry.token, entry.value]));
      return mapStrings(value, (text) => {
        let out = "";
        let from = 0;
        for (const { start, end, name } of tokens(text)) {
          const token = text.slice(start, end);
          const [kind = "", site = ""] = name.split(":");
          if (kind === "password" || kind === "code") {
            const where = at.host && !under(at.host, site) ? ` This page is ${at.host}.` : "";
            throw new Error(
              `${token} is never typed by hand: call browser_login on ${site}, which fills it.${where}`,
            );
          }
          const real = byToken.get(token);
          if (real === undefined) {
            const ours = kind === "username" || kind === "email";
            if (ours) throw new Error(`There is no ${token}. Use a placeholder you were shown.`);
            continue;
          }
          out += text.slice(from, start) + real;
          from = end;
        }
        return out + text.slice(from);
      });
    },
    async names() {
      return (await known())
        .filter((entry) => entry.kind !== "username")
        .map((entry) => entry.token);
    },
  };
}
