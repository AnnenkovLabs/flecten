import { randomBytes, randomUUID } from "node:crypto";
import { appendFile, mkdir, readFile } from "node:fs/promises";
import { dirname } from "node:path";
import type { BrowserContext, Frame } from "playwright-core";
import { z } from "zod";
import type { BrowserState } from "../../shared/browser";
import { pageFunction } from "./devtools/format";
import type { Library } from "./logins";
import { hostOfUrl, under } from "./logins/sites";

/** Notices a sign-in the person typed themselves, and offers to keep it. */

const SentSchema = z.object({ username: z.string().max(500), password: z.string().max(5_000) });
export type Sent = z.infer<typeof SentSchema>;

/** Runs before the page's scripts and takes the binding away, so only this listener has it. */
const WATCH = pageFunction(`(name) => {
  const send = window[name];
  delete window[name];
  if (!send) return;
  const report = (event) => {
    if (!event.isTrusted) return;
    const fields = [...document.querySelectorAll("input")];
    const secret = fields.filter((field) => field.type === "password" && field.value);
    const named = fields.find(
      (field) => field.value && (field.type === "email" || field.autocomplete.includes("username")),
    );
    const before = fields.slice(0, fields.indexOf(secret[0])).reverse();
    const plain = before.find((field) => field.value && ["text", "email", "tel"].includes(field.type));
    const username = (named ?? (secret.length ? plain : undefined))?.value ?? "";
    // On a form that changes a password the last one is the new one.
    const password = secret.at(-1)?.value ?? "";
    if (username || password) send({ username, password });
  };
  addEventListener("submit", report, true);
  addEventListener("keydown", (event) => event.key === "Enter" && report(event), true);
  addEventListener("click", (event) => {
    if (event.target.closest?.('button, input[type="submit"]')) report(event);
  }, true);
}`);

/** Tells what was sent from any frame of the context. */
export async function watchSubmits(
  context: BrowserContext,
  sent: (frame: Frame, login: Sent) => void,
): Promise<void> {
  const name = `flecten_${randomBytes(12).toString("hex")}`;
  await context.exposeBinding(name, (source, value) => {
    const login = SentSchema.safeParse(value);
    if (login.success) sent(source.frame, login.data);
  });
  await context.addInitScript({ content: `(${WATCH.toString()})(${JSON.stringify(name)})` });
}

export class SaveOffers {
  offer: BrowserState["offerSave"];
  #password = "";
  /** The name of a sign-in that asks for the password on its next page. */
  readonly #names = new Map<string, string>();

  constructor(
    private readonly vault: Library,
    /** Hosts the person never wants to be asked about again, one per line. */
    private readonly never: string,
    private readonly changed: () => void,
    /** A login that is new to the vault belongs to this profile. */
    private readonly profile?: string,
  ) {}

  async submitted(url: string, { username, password }: Sent): Promise<void> {
    const host = hostOfUrl(url);
    if (!host) return;
    if (!password) {
      this.#names.set(host, username);
      return;
    }
    const name = username || (this.#names.get(host) ?? "");
    const skipped = await readFile(this.never, "utf8").catch(() => "");
    if (skipped.split("\n").includes(host)) return;
    const found = (await this.vault.logins.list()).find(
      (item) =>
        item.hasPassword &&
        item.username.toLowerCase() === name.toLowerCase() &&
        item.sites.some((site) => under(host, site)),
    );
    if (found && (await this.vault.logins.reveal(found.id, "password")).value === password) return;
    const site = found?.sites.find((saved) => under(host, saved)) ?? host;
    this.#password = password;
    this.offer = { id: randomUUID(), site, username: name, update: found !== undefined };
    this.changed();
  }

  async choose(id: string, choice: "save" | "skip" | "never"): Promise<void> {
    const offer = this.offer;
    if (offer?.id !== id) return;
    if (choice === "save")
      await this.vault.add({
        cookies: [],
        passwords: [{ site: offer.site, username: offer.username, password: this.#password }],
        profile: this.profile,
      });
    if (choice === "never") {
      await mkdir(dirname(this.never), { recursive: true });
      await appendFile(this.never, `${offer.site}\n`, { mode: 0o600 });
    }
    this.offer = undefined;
    this.#password = "";
    this.changed();
  }
}
