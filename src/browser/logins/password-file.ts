import { parseCsv } from "./csv";
import type { ImportedPassword } from "./items";
import { hostOfUrl } from "./sites";

/** Header names used by browsers, 1Password, Bitwarden and Apple Passwords. */
const COLUMNS = {
  url: ["url", "login_uri", "website"],
  username: ["username", "login_username"],
  password: ["password", "login_password"],
  title: ["title", "name"],
  notes: ["notes", "note"],
  code: ["otpauth", "login_totp", "totp"],
};

/** The entries of an exported password file; the header row says which column is which. */
export function readPasswordFile(text: string): {
  passwords: ImportedPassword[];
  unreadable: number;
} {
  const [header, ...rows] = parseCsv(text);
  const names = header?.map((name) => name.trim().toLowerCase()) ?? [];
  const column = (candidates: string[]) => names.findIndex((name) => candidates.includes(name));
  const at = {
    url: column(COLUMNS.url),
    username: column(COLUMNS.username),
    password: column(COLUMNS.password),
    title: column(COLUMNS.title),
    notes: column(COLUMNS.notes),
    code: column(COLUMNS.code),
  };
  if (at.url < 0 || at.username < 0 || at.password < 0)
    throw new Error("This is not a password export: it needs url, username and password columns.");
  const passwords: ImportedPassword[] = [];
  let unreadable = 0;
  for (const row of rows) {
    // Bitwarden puts several addresses of one login into one field.
    const address = row[at.url]?.split(",")[0]?.trim() ?? "";
    const site = hostOfUrl(address.includes("://") ? address : `https://${address}`);
    const password = row[at.password];
    if (!site || !password) {
      unreadable += 1;
      continue;
    }
    passwords.push({
      site,
      username: row[at.username] ?? "",
      password,
      title: row[at.title] ?? "",
      notes: row[at.notes] ?? "",
      code: row[at.code] ?? "",
    });
  }
  return { passwords, unreadable };
}
