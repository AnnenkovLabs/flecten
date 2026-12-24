// The names under which the person's own data reaches a model. The runtime hides and fills with
// them; the person's window puts the values back. Both work them out from the same lists.
import { CONTACT_FIELDS, type Contact, type LoginItem } from "./browser-library";

export interface Placeholder {
  token: string;
  value: string;
  kind: "username" | "email" | "contact";
  /** The site a username belongs to. */
  site?: string;
}

export function isEmail(value: string): boolean {
  const at = value.indexOf("@");
  return at > 0 && value.indexOf(".", at) > at + 1 && !value.includes(" ");
}

/** Letters and digits of any script with case, digits and `_`. */
export function isWordChar(char: string | undefined): boolean {
  if (!char) return false;
  return char.toLowerCase() !== char.toUpperCase() || (char >= "0" && char <= "9") || char === "_";
}

const labelName = (label: string) =>
  [...label.trim().toLowerCase()]
    .map((char) => (isWordChar(char) || char === "-" ? char : "-"))
    .join("");

export type NamedLogin = Pick<LoginItem, "id" | "sites" | "username" | "createdAt">;

export function placeholders(
  logins: readonly NamedLogin[],
  contacts: readonly Contact[],
): Placeholder[] {
  const found: Placeholder[] = [];
  const taken = new Set<string>();
  const add = (name: string, entry: Omit<Placeholder, "token">) => {
    if (!entry.value) return;
    let token = `[[${name}]]`;
    for (let next = 2; taken.has(token); next += 1) token = `[[${name}:${next}]]`;
    taken.add(token);
    found.push({ token, ...entry });
  };
  let email = 0;
  for (const contact of contacts) {
    const label = labelName(contact.label);
    for (const field of CONTACT_FIELDS)
      add(`${label}.${field}`, {
        value: contact.fields[field] ?? "",
        kind: field === "email" ? "email" : "contact",
      });
    for (const value of contact.emails) {
      email += 1;
      add(`email:${email}`, { value, kind: "email" });
    }
    for (const value of contact.phones) add(`${label}.tel`, { value, kind: "contact" });
  }
  // Oldest first, so a new account never renames the ones before it.
  const seen = new Set<string>();
  for (const login of [...logins].sort(
    (a, b) => a.createdAt - b.createdAt || a.id.localeCompare(b.id),
  )) {
    const [site] = login.sites;
    const known = `${site}\0${login.username.toLowerCase()}`;
    if (!site || !login.username || seen.has(known)) continue;
    seen.add(known);
    add(`username:${site}`, { value: login.username, kind: "username", site });
  }
  return found;
}

/** The text as the person reads it: every known placeholder with its value. */
export function showPlaceholders(text: string, entries: readonly Placeholder[]): string {
  return entries.reduce((out, { token, value }) => out.replaceAll(token, () => value), text);
}
