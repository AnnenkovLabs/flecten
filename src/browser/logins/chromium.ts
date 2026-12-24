import { createHash } from "node:crypto";
import { join } from "node:path";
import { chromiumDecrypt, type Decrypt } from "./chromium-keys";
import { expired, sameSiteOf, usableCookie } from "./cookie";
import type { Host } from "./host";
import { type ProfileData, utf8 } from "./profile-data";
import { type Row, readDatabase, tableRows } from "./profile-db";
import { hostOf, hostOfUrl } from "./sites";
import { CHROMIUM_LOGIN_FILES, chromiumCookieFiles, type Profile } from "./sources";

/** Seconds between 1601, where Chromium starts counting, and 1970. */
const EPOCH_1601 = 11_644_473_600;

const bytes = (value: unknown) => (value instanceof Uint8Array ? value : new Uint8Array());

function cookieEntries(rows: Row[], version: number, decrypt: Decrypt): ProfileData["cookies"] {
  return rows.flatMap((row) => {
    // Partitioned cookies are left out, see the vault.
    if (row.top_frame_site_key) return [];
    const domain = String(row.host_key);
    const session = row.has_expires === 0 || !row.expires_utc;
    const expires = session ? -1 : Number(row.expires_utc) / 1e6 - EPOCH_1601;
    if (expired({ expires })) return [];
    const cookie = (value: string) =>
      usableCookie({
        name: String(row.name),
        value,
        domain,
        path: String(row.path),
        expires,
        httpOnly: Boolean(row.is_httponly ?? row.httponly),
        secure: Boolean(row.is_secure ?? row.secure),
        sameSite: sameSiteOf(row.samesite),
      });
    const encrypted = bytes(row.encrypted_value);
    /** Version 24 and later puts the hash of the host before the value. */
    const unwrap = (plain: Buffer) => {
      if (version < 24) return utf8(plain);
      const hash = createHash("sha256").update(domain).digest();
      return hash.equals(plain.subarray(0, 32)) ? utf8(plain.subarray(32)) : undefined;
    };
    const open = async () => {
      if (encrypted.length === 0) return cookie(String(row.value));
      const value = await decrypt(encrypted, unwrap);
      return value === undefined ? undefined : cookie(value);
    };
    return [{ host: hostOf(domain), open }];
  });
}

function passwordEntries(rows: Row[], decrypt: Decrypt): ProfileData["passwords"] {
  return rows.flatMap((row) => {
    const host = hostOfUrl(String(row.origin_url));
    const encrypted = bytes(row.password_value);
    // Blocked sites and sign-ins through another provider have no password.
    if (!host || row.blacklisted_by_user || encrypted.length === 0) return [];
    const username = String(row.username_value ?? "");
    const open = async () => {
      const password = await decrypt(encrypted, utf8);
      return password ? { site: host, username, password } : undefined;
    };
    return [{ host, open }];
  });
}

export async function readChromium(
  profile: Profile,
  host: Host,
  signal: AbortSignal,
): Promise<ProfileData> {
  const decrypt = chromiumDecrypt(profile.browser, profile.root, host, signal);
  let cookies: ProfileData["cookies"] = [];
  for (const file of chromiumCookieFiles(profile.dir)) {
    const found = await readDatabase(file, (db) => {
      const rows = tableRows(db, "cookies", [
        "host_key",
        "name",
        "value",
        "encrypted_value",
        "path",
        "expires_utc",
      ]);
      const meta = db
        .query<{ value: string }, []>("SELECT value FROM meta WHERE key = 'version'")
        .get();
      return cookieEntries(rows, Number(meta?.value ?? 0), decrypt);
    });
    if (found) {
      cookies = found;
      break;
    }
  }
  const logins = new Map<string, Row>();
  for (const file of CHROMIUM_LOGIN_FILES) {
    const rows = await readDatabase(join(profile.dir, file), (db) =>
      tableRows(db, "logins", ["origin_url", "username_value", "password_value"]),
    );
    for (const row of rows ?? []) logins.set(`${row.origin_url}\0${row.username_value}`, row);
  }
  return { cookies, passwords: passwordEntries([...logins.values()], decrypt) };
}
