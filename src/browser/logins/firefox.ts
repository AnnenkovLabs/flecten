import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import { expired, sameSiteOf, usableCookie } from "./cookie";
import { openField, openProtected } from "./nss";
import { type ProfileData, utf8 } from "./profile-data";
import { type Row, readDatabase, tableRows } from "./profile-db";
import { hostOf, hostOfUrl } from "./sites";

const KEY_ID = Buffer.from("f8000000000000000000000000000001", "hex");

const LoginsSchema = z.object({
  logins: z.array(
    z.object({
      hostname: z.string(),
      encryptedUsername: z.string(),
      encryptedPassword: z.string(),
    }),
  ),
});

function cookieEntries(rows: Row[], milliseconds: boolean): ProfileData["cookies"] {
  return rows.flatMap((row) => {
    const origin = String(row.originAttributes ?? "");
    // Partitioned cookies are left out, see the vault.
    if (origin.includes("partitionKey=")) return [];
    const expiry = Number(row.expiry);
    const cookie = usableCookie({
      name: String(row.name),
      value: String(row.value),
      domain: String(row.host),
      path: String(row.path),
      expires: expiry > 0 ? (milliseconds ? expiry / 1000 : expiry) : -1,
      httpOnly: Boolean(row.isHttpOnly),
      secure: Boolean(row.isSecure),
      sameSite: sameSiteOf(row.sameSite),
    });
    if (!cookie || expired(cookie)) return [];
    return [{ host: hostOf(cookie.domain), open: async () => cookie }];
  });
}

/** Master keys of the profile; none when a primary password protects them. */
async function masterKeys(dir: string): Promise<Buffer[]> {
  try {
    const stored = await readDatabase(join(dir, "key4.db"), (db) => ({
      check: db
        .query<{ item1: Uint8Array; item2: Uint8Array }, []>(
          "SELECT item1, item2 FROM metaData WHERE id = 'password'",
        )
        .get(),
      keys: tableRows(db, "nssPrivate", ["a11", "a102"]),
    }));
    if (!stored?.check) return [];
    const salt = Buffer.from(stored.check.item1);
    const check = openProtected(Buffer.from(stored.check.item2), salt, "");
    if (!check.toString("latin1").startsWith("password-check")) return [];
    return stored.keys.flatMap(({ a11, a102 }) =>
      a11 instanceof Uint8Array && a102 instanceof Uint8Array && KEY_ID.equals(a102)
        ? [openProtected(Buffer.from(a11), salt, "")]
        : [],
    );
  } catch {
    return [];
  }
}

async function passwordEntries(dir: string): Promise<ProfileData["passwords"]> {
  let logins: z.infer<typeof LoginsSchema>["logins"];
  try {
    const text = await readFile(join(dir, "logins.json"), "utf8");
    logins = LoginsSchema.parse(JSON.parse(text)).logins;
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return [];
    // The parser's own message can quote the file.
    throw new Error("The saved logins of that Firefox profile cannot be read.");
  }
  let keys: Promise<Buffer[]> | undefined;
  const field = async (value: string) => {
    keys ??= masterKeys(dir);
    const found = openField(value, await keys);
    for (const plain of found) {
      const text = utf8(plain);
      if (text !== undefined) return text;
    }
    return undefined;
  };
  return logins.flatMap((login) => {
    const host = hostOfUrl(login.hostname);
    if (!host) return [];
    const open = async () => {
      try {
        const username = await field(login.encryptedUsername);
        const password = await field(login.encryptedPassword);
        return username === undefined || !password ? undefined : { site: host, username, password };
      } catch {
        return undefined;
      }
    };
    return [{ host, open }];
  });
}

export async function readFirefox(dir: string): Promise<ProfileData> {
  const cookies = await readDatabase(join(dir, "cookies.sqlite"), (db) => {
    const rows = tableRows(db, "moz_cookies", ["name", "value", "host", "path", "expiry"]);
    // The default container comes last, so it wins over the same cookie of another one.
    rows.sort((a, b) => String(b.originAttributes).localeCompare(String(a.originAttributes)));
    const version = db.query<{ user_version: number }, []>("PRAGMA user_version").get();
    // From schema 16 on, expiry is in milliseconds.
    return cookieEntries(rows, (version?.user_version ?? 0) >= 16);
  });
  return { cookies: cookies ?? [], passwords: await passwordEntries(dir) };
}
