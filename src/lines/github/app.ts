import { dirname } from "node:path";
import { z } from "zod";
import { loadSecrets, saveSecrets } from "../../config/secrets";
import { registerRedactionSecret } from "../../util/redact";
import type { LinesRuntime } from "../runtime";
import { Api, cached, forgetToken, forgetTokens, remember } from "./api";
import { appJwt, HOOK, KEY } from "./crypto";
import { PERMISSIONS } from "./permissions";
import { AccessToken, AppInfo, Conversion, Installation, Repositories } from "./schemas";
import { Store } from "./store";

const HOMEPAGE = "https://github.com/AnnenkovLabs/flecten";
const EVENTS = [
  "issue_comment",
  "pull_request_review_comment",
  "issues",
  "pull_request",
  "check_run",
];
const html = (text: string) =>
  text
    .split("&")
    .join("&amp;")
    .split("<")
    .join("&lt;")
    .split(">")
    .join("&gt;")
    .split('"')
    .join("&quot;");

/** The person's own GitHub App: its identity, its key and the repositories it was installed on. */
export class GitHubApp {
  readonly store;
  readonly api = new Api();
  private key = "";
  private forget: (() => void)[] = [];
  private listener: ReturnType<typeof Bun.serve> | undefined;
  readonly profile;
  constructor(private home: LinesRuntime) {
    this.store = new Store(home.files);
    this.profile = dirname(home.options.cwd);
  }

  get app() {
    return this.store.data.app;
  }
  /** Where webhooks arrive: the Flecten server, when Lines runs on one. */
  get hook() {
    const url = process.env.FLECTEN_SERVER_URL;
    return url ? `${url.endsWith("/") ? url.slice(0, -1) : url}/api/github/webhook` : undefined;
  }
  get person() {
    const { personLogin, installations } = this.store.data;
    return personLogin ?? installations.find((i) => i.type === "User")?.account;
  }

  async init() {
    const secrets = await loadSecrets(this.profile, [KEY, HOOK]);
    this.key = secrets[KEY] ?? "";
    for (const value of [secrets[KEY], secrets[HOOK]])
      if (value) this.forget.push(registerRedactionSecret(value));
  }

  stop() {
    this.listener?.stop(true);
    for (const release of this.forget) release();
    forgetTokens();
  }

  /** A token for one installation, or the App's own JWT when no installation is given. */
  async token(installation?: number, signal?: AbortSignal) {
    const app = this.app;
    if (!app || !this.key) throw new Error("GitHub is not connected.");
    const jwt = await appJwt(app.id, this.key);
    if (installation === undefined) return jwt;
    const known = cached(installation);
    if (known) return known;
    const { data } = await this.api.send(
      "POST",
      `/app/installations/${installation}/access_tokens`,
      jwt,
      AccessToken,
      { signal, body: {} },
    );
    if (!data) throw new Error("GitHub gave no token.");
    remember(installation, data.token, data.expires_at);
    return data.token;
  }

  /** The installation that can see `repo`. */
  installationOf(repo: string) {
    const found = this.store.data.installations.find((i) =>
      i.repositories.some((r) => r.fullName === repo),
    );
    if (!found) throw new Error(`The GitHub App is not installed on ${repo}.`);
    return found.id;
  }
  async repoToken(repo: string, signal?: AbortSignal) {
    return this.token(this.installationOf(repo), signal);
  }

  async refresh(signal?: AbortSignal) {
    if (!this.app) return;
    const jwt = await this.token(undefined, signal);
    const list = await this.api.send(
      "GET",
      "/app/installations?per_page=100",
      jwt,
      Installation.array(),
      { signal },
    );
    const info = await this.api.send("GET", "/app", jwt, AppInfo, { signal });
    if (info.data?.permissions) this.app.permissions = info.data.permissions;
    const installations = [];
    for (const item of list.data ?? []) {
      const before = this.store.data.installations.find((i) => i.id === item.id);
      // A token keeps the permissions it was made with.
      if (JSON.stringify(before?.permissions) !== JSON.stringify(item.permissions))
        forgetToken(item.id);
      const token = await this.token(item.id, signal);
      const repositories = [];
      for (let page = 1; ; page++) {
        const { data } = await this.api.send(
          "GET",
          `/installation/repositories?per_page=100&page=${page}`,
          token,
          Repositories,
          { signal },
        );
        const batch = data?.repositories ?? [];
        repositories.push(
          ...batch.map((r) => ({ fullName: r.full_name, defaultBranch: r.default_branch })),
        );
        if (batch.length < 100) break;
      }
      installations.push({
        id: item.id,
        account: item.account?.login ?? "",
        type: item.account?.type ?? "",
        ...(item.permissions ? { permissions: item.permissions } : {}),
        ...(item.html_url ? { url: item.html_url } : {}),
        repositories,
      });
    }
    this.store.data.installations = installations;
    this.store.data.refreshedAt = Date.now();
    await this.store.save();
  }

  /** Starts the manifest flow: one loopback page that sends the person to GitHub, closed after the redirect or ten minutes. */
  async connect() {
    this.listener?.stop(true);
    const state = crypto.randomUUID();
    const name = `Flecten ${crypto.randomUUID().slice(0, 4)}`;
    const manifest = (port: number) => ({
      name,
      url: HOMEPAGE,
      redirect_url: `http://127.0.0.1:${port}/github/created`,
      public: false,
      hook_attributes: this.hook
        ? { url: this.hook, active: true }
        : { url: "https://example.com/flecten-unused", active: false },
      default_permissions: PERMISSIONS,
      default_events: this.hook ? EVENTS : [],
    });
    const timer = setTimeout(() => server.stop(true), 10 * 60_000);
    timer.unref();
    const server: Bun.Server<undefined> = Bun.serve({
      hostname: "127.0.0.1",
      port: 0,
      fetch: async (request) => {
        const url = new URL(request.url);
        if (url.searchParams.get("state") !== state)
          return new Response("Not found", { status: 404 });
        if (url.pathname === "/start")
          return new Response(
            `<!doctype html><title>Flecten</title><p>Opening GitHub</p><form id="f" method="post" action="https://github.com/settings/apps/new?state=${state}"><input type="hidden" name="manifest" value="${html(JSON.stringify(manifest(server.port ?? 0)))}"></form><script>document.getElementById("f").submit()</script>`,
            { headers: { "Content-Type": "text/html; charset=utf-8" } },
          );
        const code = z.string().min(1).max(200).safeParse(url.searchParams.get("code"));
        if (url.pathname !== "/github/created" || !code.success)
          return new Response("Not found", { status: 404 });
        try {
          const slug = await this.created(code.data);
          return Response.redirect(`https://github.com/apps/${slug}/installations/new`, 302);
        } catch {
          return new Response(
            "Flecten could not finish connecting. Close this tab and try again.",
            { status: 502 },
          );
        } finally {
          clearTimeout(timer);
          setTimeout(() => server.stop(true), 100);
        }
      },
    });
    this.listener = server;
    return { url: `http://127.0.0.1:${server.port}/start?state=${state}` };
  }

  /** Exchanges the manifest code for the App's credentials. */
  private async created(code: string) {
    const { data } = await this.api.send(
      "POST",
      `/app-manifests/${encodeURIComponent(code)}/conversions`,
      "",
      Conversion,
      { body: {} },
    );
    if (!data) throw new Error("GitHub gave no App.");
    await saveSecrets(this.profile, { [KEY]: data.pem, [HOOK]: data.webhook_secret ?? "" });
    await this.init();
    this.store.data.app = { id: data.id, slug: data.slug, botLogin: `${data.slug}[bot]` };
    await this.store.save();
    this.home.changed();
    return data.slug;
  }

  async disconnect() {
    const slug = this.app?.slug;
    await saveSecrets(this.profile, {}, { deletes: [KEY, HOOK] });
    this.stop();
    this.key = "";
    Object.assign(this.store.data, {
      app: undefined,
      installations: [],
      etags: {},
      cursors: {},
      updates: {},
      alerts: {},
      personLogin: undefined,
    });
    await this.store.save();
    this.home.changed();
    return {
      url: slug
        ? `https://github.com/settings/apps/${slug}/advanced`
        : "https://github.com/settings/apps",
    };
  }
}
