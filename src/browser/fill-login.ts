import type { Frame, Locator, Page } from "playwright-core";
import { MAIN_PROFILE } from "../../shared/browser-library";
import { settle } from "./actions";
import type { Library, UsableLogin } from "./logins";
import { hostOfUrl } from "./logins/sites";
import type { SessionTab } from "./tab";

/** Fills a saved login into the page; neither password nor code is ever said. */

const USERNAME =
  'input[autocomplete~="username"]:visible, input[autocomplete~="email"]:visible, input[type="email"]:visible';
const PASSWORD = 'input[type="password"]:visible';
const CODE =
  'input[autocomplete~="one-time-code"]:visible, input[name="otp"]:visible, input[name="totp"]:visible';
const TEXT = 'input:not([type]):visible, input[type="text"]:visible, input[type="tel"]:visible';
const STEP = { timeout: 10_000 };
/** Waits out what a failed fill would tell: its error quotes what was typed. */
const UNTAKEN =
  "The login fields did not take the input. Use browser_look and fill what is not secret, or hand off.";

export interface LoginFill {
  ok: boolean;
  /** Line of Flecten about what happened. */
  note: string;
}

export interface LoginOptions {
  username?: string | undefined;
  submit?: boolean | undefined;
  create?: boolean | undefined;
}

export interface LoginContext {
  vault: Library;
  /** Id of the profile the browser is signed in with. */
  profile: string;
  signal: AbortSignal;
  /** Told a password or code before it goes into the page. */
  secret(site: string, value: string, kind?: "password" | "code"): void;
  /** Told a username that is new to the vault. */
  named(site: string, username: string): void;
  /** Asks the person before a login of theirs is used; throws when they refuse. */
  approve(login: { id: string; site: string; username: string }): Promise<void>;
}

interface Form {
  frame: Frame;
  host: string;
  /** The page asks for the one-time code only. */
  code: boolean;
}

async function has(locator: Locator): Promise<boolean> {
  return (await locator.count().catch(() => 0)) > 0;
}

const failed = (note: string): LoginFill => ({ ok: false, note });

/** Whether a login is kept to another profile than the browser's. */
export const elsewhere = ({ profile }: UsableLogin, current: string | undefined): boolean =>
  profile !== undefined && profile !== current;

/** Profile names by id, as the agent is told them. */
async function profileNames(vault: Library): Promise<Map<string, string>> {
  const all = await vault.profiles.list();
  return new Map(all.map(({ id, name }) => [id, name || MAIN_PROFILE]));
}

export async function belongs(vault: Library, login: UsableLogin): Promise<LoginFill> {
  const name = (await profileNames(vault)).get(login.profile ?? MAIN_PROFILE);
  return failed(
    `The login ${login.title} belongs to the profile ${name}. Open the browser with that profile.`,
  );
}

async function choice(vault: Library, host: string, logins: UsableLogin[]): Promise<LoginFill> {
  const names = await profileNames(vault);
  const lines = logins.map(({ title, username, profile }) => {
    const where = names.size > 1 && profile ? `, profile ${names.get(profile)}` : "";
    return `- ${title}: ${username || "no username"}${where}`;
  });
  return failed(
    [
      `${logins.length} logins are saved for ${host}. Call browser_login with the \`username\` of the one the person means. If nothing says which, ask them; do not try one after another.`,
      ...lines,
    ].join("\n"),
  );
}

/** The username field: by autocomplete or type, else the text field of the password's form. */
async function userField(frame: Frame): Promise<Locator | undefined> {
  const named = frame.locator(USERNAME).first();
  if (await has(named)) return named;
  const form = frame.locator("form").filter({ has: frame.locator(PASSWORD) });
  const beside = ((await has(form)) ? form : frame.locator("body")).locator(TEXT).first();
  return (await has(beside)) ? beside : undefined;
}

/** A login goes only into a frame of the host it was saved for. */
async function findForm(tab: SessionTab): Promise<Form | undefined> {
  for (const frame of tab.page.frames()) {
    const host = hostOfUrl(frame.url());
    if (!host) continue;
    if ((await has(frame.locator(PASSWORD))) || (await has(frame.locator(USERNAME))))
      return { frame, host, code: false };
    if (await has(frame.locator(CODE))) return { frame, host, code: true };
  }
  return undefined;
}

async function fillCode(
  page: Page | Frame,
  host: string,
  login: UsableLogin,
  submit: boolean | undefined,
  context: LoginContext,
): Promise<boolean> {
  const code = await context.vault.code(login.id);
  if (!code) return false;
  context.secret(host, code.value, "code");
  const field = page.locator(CODE).first();
  await field.fill("", STEP);
  // Key by key, so that a row of one-digit boxes moves on by itself.
  await field.pressSequentially(code.value, STEP);
  // A form of boxes often sends itself and is gone by now.
  if (submit !== false) await field.press("Enter", { timeout: 2_000 }).catch(() => undefined);
  return true;
}

/** A new account: a strong password goes into every password field and into the vault. */
async function create(
  tab: SessionTab,
  { frame, host }: Form,
  logins: UsableLogin[],
  options: LoginOptions,
  context: LoginContext,
): Promise<LoginFill> {
  const passwords = frame.locator(PASSWORD);
  const count = await passwords.count();
  if (!count) return failed("No password field on this page. Open the sign-up form first.");
  const field = await userField(frame);
  const username = options.username ?? (await field?.inputValue(STEP).catch(() => ""));
  if (!username) return failed("Give `username`, or fill that field first, then call again.");
  const wanted = username.toLowerCase();
  if (logins.some((login) => login.site === host && login.username.toLowerCase() === wanted))
    return failed(`A login for this username on ${host} is saved already. Sign in without create.`);
  const password = context.vault.logins.generate({
    length: 20,
    digits: true,
    symbols: true,
    words: false,
  });
  context.secret(host, password);
  context.named(host, username);
  try {
    if (options.username && field) await field.fill(options.username, STEP);
    for (let at = 0; at < count; at += 1) await passwords.nth(at).fill(password, STEP);
  } catch {
    context.signal.throwIfAborted();
    return failed(UNTAKEN);
  }
  // Saved before the form is sent: a password the site takes must never be lost.
  const { profile } = context;
  await context.vault.add({
    cookies: [],
    passwords: [{ site: host, username, password }],
    profile,
  });
  if (options.submit !== false) {
    await passwords
      .nth(count - 1)
      .press("Enter", STEP)
      .catch(() => undefined);
    await settle(tab, context.signal);
  }
  const sent = options.submit === false ? "" : " and sent the form";
  return {
    ok: true,
    note: `Made a strong password for ${username} on ${host} and saved it${sent}. Check on the page that the account was made.`,
  };
}

export async function fillLogin(
  tab: SessionTab,
  options: LoginOptions,
  context: LoginContext,
): Promise<LoginFill> {
  const { vault, signal } = context;
  const form = await findForm(tab);
  if (!form)
    return failed(
      "No sign-in field on this page. Open the sign-in form first, then call browser_login.",
    );
  const { frame, host } = form;
  const saved = await vault.use(host, context.profile);
  if (options.create) return create(tab, form, saved, options, context);
  const wanted = options.username?.toLowerCase();
  const named = wanted ? saved.filter((entry) => entry.username.toLowerCase() === wanted) : saved;
  const here = named.filter((entry) => !elsewhere(entry, context.profile));
  const usable = here.filter(
    (entry) => entry.use !== "never" && (form.code ? entry.hasCode : entry.password !== undefined),
  );
  // The only one kept for this profile is the one meant.
  const own = usable.filter((entry) => entry.profile === context.profile);
  const [login, other] = own.length === 1 ? own : usable;
  if (!login) {
    if (here.some((entry) => entry.use === "never"))
      return failed(
        `The person keeps the login for ${host} to themselves. Ask them with a \`handoff\` step to sign in here.`,
      );
    const away = named.find((entry) => elsewhere(entry, context.profile) && entry.use !== "never");
    if (away) return belongs(vault, away);
    return failed(
      `No saved ${form.code ? "one-time code" : "login"} for ${host}. Ask the person with a \`handoff\` step to sign in here.`,
    );
  }
  if (other) return choice(vault, host, usable);
  if (login.use === "ask")
    await context.approve({ id: login.id, site: host, username: login.username });

  const sent = options.submit === false ? "" : " and sent the form";
  const as = login.username ? ` as ${login.username}` : "";
  try {
    if (form.code) {
      await fillCode(frame, host, login, options.submit, context);
      await settle(tab, signal);
      return { ok: true, note: `Filled the one-time code for ${host}${as}.` };
    }
    const username = await userField(frame);
    let field = frame.locator(PASSWORD).first();
    if (username && login.username) await username.fill(login.username, STEP);
    if (!(await has(field))) {
      // Two steps: the name first, the password appears after sending it.
      await username?.press("Enter", STEP);
      await settle(tab, signal);
      field = tab.page.locator(PASSWORD).first();
      await field.waitFor({ state: "visible", ...STEP });
      if (hostOfUrl(tab.page.url()) !== host)
        return failed(
          `The password step is on another site than ${host}. Call browser_login again.`,
        );
    }
    const password = login.password ?? "";
    context.secret(host, password);
    await field.fill(password, STEP);
    if (options.submit !== false) await field.press("Enter", STEP);
    await settle(tab, signal);
    let code = "";
    if (login.hasCode) {
      const asked = tab.page.locator(CODE).first();
      const here = hostOfUrl(tab.page.url()) === host && (await has(asked));
      if (here && (await fillCode(tab.page, host, login, options.submit, context))) {
        await settle(tab, signal);
        code = " The one-time code was filled too.";
      } else
        code = " If a page now asks for a one-time code, call browser_login again: it is saved.";
    }
    return { ok: true, note: `Filled the saved login for ${host}${as}${sent}.${code}` };
  } catch {
    signal.throwIfAborted();
    return failed(UNTAKEN);
  }
}
