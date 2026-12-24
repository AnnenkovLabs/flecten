import { randomUUID } from "node:crypto";
import { z } from "zod";
import type { BrowserState } from "../../shared/browser";
import { belongs, elsewhere, type LoginContext, type LoginFill } from "./fill-login";
import type { Library } from "./logins";
import { hostOfUrl, under } from "./logins/sites";
import type { PasskeyHandlers, PasskeyRequest } from "./passkeys";

/** The passkey request a page waits on: the agent answers it, or the person while in control. */

const OptionsSchema = z.object({
  rpId: z.string().optional(),
  rp: z.object({ id: z.string().optional() }).optional(),
  user: z.object({ name: z.string() }).optional(),
});
/** The choice that means "a new login" for a passkey that is being made. */
const NEW = "new";

interface Pending {
  id: string;
  request: PasskeyRequest;
  create: boolean;
  /** Host of the frame that asks. */
  site: string;
  rpId: string;
  userName: string;
  logins: { id: string; username: string }[];
  resolve(credential: object): void;
  reject(reason: unknown): void;
}

const refused = () => new DOMException("The request was refused.", "NotAllowedError");

export class PasskeyRequests {
  #pending: Pending | undefined;

  constructor(
    private readonly vault: Library,
    private readonly changed: () => void,
    private readonly profile?: string,
  ) {}

  readonly handlers: PasskeyHandlers = {
    create: (request) => this.#wait(request, true),
    get: (request) => this.#wait(request, false),
  };

  /** The question for the person's window. */
  get shown(): BrowserState["passkey"] {
    const pending = this.#pending;
    if (!pending?.logins.length) return undefined;
    const { id, site, create, logins } = pending;
    return { id, site, create, logins: logins.slice(0, 50) };
  }

  /** What ends an agent's step: a request the page does not merely keep open for autofill. */
  notice(): string | undefined {
    const pending = this.#pending;
    if (!pending || pending.request.conditional) return undefined;
    return `The site asks for a passkey of ${pending.rpId}. Use browser_login with passkey.`;
  }

  async #wait(request: PasskeyRequest, create: boolean): Promise<object> {
    const site = hostOfUrl(request.origin);
    const options = OptionsSchema.parse(request.options);
    if (!site) throw refused();
    const rpId = (create ? options.rp?.id : options.rpId) ?? site;
    const userName = options.user?.name ?? "";
    const own = (await this.vault.logins.list()).filter((item) =>
      item.sites.some((saved) => under(site, saved)),
    );
    const wanted = userName.toLowerCase();
    const fitting = own.filter((item) =>
      create ? item.username.toLowerCase() === wanted : item.passkeys > 0,
    );
    let logins = fitting
      .filter((item) => item.profile === undefined || item.profile === this.profile)
      .map(({ id, username }) => ({ id, username }));
    if (create && !logins.length) logins = [{ id: NEW, username: userName }];
    // Nothing here could answer; a quiet autofill request just waits until the page leaves.
    // One of another profile still waits, so that the agent is told which profile to open.
    if (!logins.length && !fitting.length && !request.conditional) throw refused();

    this.#pending?.reject(refused());
    const id = randomUUID();
    const { promise, resolve, reject } = Promise.withResolvers<object>();
    this.#pending = { id, request, create, site, rpId, userName, logins, resolve, reject };
    const gone = () => reject(refused());
    request.signal.addEventListener("abort", gone, { once: true });
    this.changed();
    try {
      return await promise;
    } finally {
      request.signal.removeEventListener("abort", gone);
      if (this.#pending?.id === id) this.#pending = undefined;
      this.changed();
    }
  }

  #make(pending: Pending, login?: string): Promise<object> {
    const { options, origin } = pending.request;
    return pending.create
      ? this.vault.createPasskey(options, origin, this.profile)
      : this.vault.signPasskey(options, origin, login);
  }

  /** The person's answer; without a login the request is refused. */
  async person(id: string, login: string | undefined): Promise<void> {
    const pending = this.#pending;
    if (pending?.id !== id) return;
    // Only one that was offered: the vault itself signs with a login of any profile.
    if (!pending.logins.some((offered) => offered.id === login)) return pending.reject(refused());
    await this.#make(pending, login).then(pending.resolve, pending.reject);
  }

  /** `browser_login` with `passkey`. A login the person keeps to themselves is never used. */
  async answer(approve: LoginContext["approve"], after: () => Promise<void>): Promise<LoginFill> {
    const pending = this.#pending;
    if (!pending)
      return {
        ok: false,
        note: "No passkey request waits on this page. Press the site's passkey button first.",
      };
    const { site, rpId, create, userName } = pending;
    const saved = await this.vault.use(site, this.profile);
    const fits = (entry: (typeof saved)[number]) =>
      create
        ? entry.username.toLowerCase() === userName.toLowerCase()
        : entry.passkeys.some((key) => key.rpId === rpId);
    const here = saved.filter((entry) => !elsewhere(entry, this.profile) && fits(entry));
    const login = here.find((entry) => entry.use !== "never") ?? here[0];
    const away = login ? undefined : saved.find(fits);
    if (away) return belongs(this.vault, away);
    if (login?.use === "never")
      return {
        ok: false,
        note: `The person keeps the login for ${site} to themselves. Ask them with a \`handoff\` step.`,
      };
    if (!create && !login)
      return {
        ok: false,
        note: `No saved passkey for ${rpId}. Ask the person with a \`handoff\` step to sign in here.`,
      };
    if (login?.use === "ask") await approve({ id: login.id, site, username: login.username });
    try {
      pending.resolve(await this.#make(pending, login?.id));
    } catch (error) {
      pending.reject(error);
      return { ok: false, note: `The passkey was refused: ${(error as Error).message}` };
    }
    await after();
    const who = login?.username || userName;
    const done = create ? "Made and saved" : "Signed with";
    return { ok: true, note: `${done} the passkey of ${rpId}${who ? ` for ${who}` : ""}.` };
  }
}
