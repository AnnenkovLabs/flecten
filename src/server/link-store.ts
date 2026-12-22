import { existsSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { z } from "zod";
import { atomicWrite } from "../util/atomic";
import { registerRedactionSecret } from "../util/redact";

const Saved = z.object({
  url: z.string().url(),
  deviceId: z.string().min(1),
  serverName: z.string().nullable().default(null),
  serverVersion: z.string().nullable().default(null),
  /** The server's Lines home, so the desktop can show it before the link is up. */
  serverHome: z.string().nullable().default(null),
  shared: z.array(z.string()).default([]),
});
const Secret = z.object({ deviceSecret: z.string().min(1) });
export type SavedLink = z.infer<typeof Saved>;

/** The link of this computer: public facts in `link/link.json`, the device secret apart in `link/secrets.json`. */
export class LinkStore {
  readonly #dir: string;
  saved: SavedLink | undefined;
  secret: string | undefined;

  constructor(profile: string) {
    this.#dir = join(profile, "link");
    const read = (name: string) => {
      const path = join(this.#dir, name);
      return existsSync(path) ? JSON.parse(readFileSync(path, "utf8")) : undefined;
    };
    const saved = Saved.safeParse(read("link.json"));
    const secret = Secret.safeParse(read("secrets.json"));
    if (saved.success && secret.success) {
      this.saved = saved.data;
      this.secret = secret.data.deviceSecret;
      registerRedactionSecret(this.secret);
    }
  }

  /** The cookie value of the device, as the server issued it. */
  get cookie() {
    return this.saved && this.secret ? `${this.saved.deviceId}.${this.secret}` : undefined;
  }

  async save(saved: SavedLink, secret = this.secret) {
    if (!secret) throw new Error("A link needs a device secret.");
    if (secret !== this.secret) registerRedactionSecret(secret);
    this.secret = secret;
    this.saved = saved;
    await atomicWrite(
      join(this.#dir, "secrets.json"),
      `${JSON.stringify({ deviceSecret: secret })}\n`,
      0o600,
    );
    await atomicWrite(join(this.#dir, "link.json"), `${JSON.stringify(saved)}\n`, 0o600);
  }

  forget() {
    this.saved = undefined;
    this.secret = undefined;
    rmSync(this.#dir, { recursive: true, force: true });
  }
}
