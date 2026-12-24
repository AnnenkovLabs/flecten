import { randomBytes } from "node:crypto";
import {
  type AuthOptions,
  auth,
  computeScopeUnion,
  discoverOAuthServerInfo,
  type OAuthClientInformationContext,
  type OAuthClientProvider,
  type OAuthDiscoveryState,
  refreshAuthorization,
  type StoredOAuthClientInformation,
  type StoredOAuthTokens,
  selectResourceURL,
} from "@modelcontextprotocol/client";
import { z } from "zod";
import type { McpProblem } from "../../shared/mcp";
import type { McpHttpServerConfig } from "./config";
import type { McpSecureStore, TokenProvider } from "./oauth";
import { McpClientRegistrationError, mcpProblem } from "./problem";

function page(status: number, title: string, text: string): Response {
  return new Response(
    `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>${title}</title><style>:root{color-scheme:light dark}body{font-family:system-ui,sans-serif;text-align:center;margin:20vh 1rem}</style></head><body><h1>${title}</h1><p>${text}</p></body></html>`,
    { status, headers: { "content-type": "text/html; charset=utf-8" } },
  );
}
const failed = () => page(400, "Sign-in did not finish", "Return to Flecten and try again.");

/** One address for every sign-in: services without app registration ask the person to enter it. */
const REDIRECT_PORT = 47823;
export const MCP_REDIRECT = `http://127.0.0.1:${REDIRECT_PORT}/oauth/callback`;

const TokenSchema = z.object({
  access_token: z.string().min(1).max(16384),
  token_type: z.string(),
  refresh_token: z.string().optional(),
  expires_in: z.number().optional(),
  scope: z.string().optional(),
  issuer: z.string().optional(),
  expiresAt: z.number().optional(),
});
const ClientSchema = z
  .object({
    client_id: z.string().min(1),
    client_secret: z.string().optional(),
    issuer: z.string().optional(),
  })
  .passthrough();

export interface McpAuthorization {
  server: string;
  state: "pending" | "authorized" | "error";
  url?: string;
  error?: string;
}

/** SDK OAuth provides discovery, PKCE, refresh and issuer binding. Tokens never enter the UI. */
export class McpOAuthClient implements OAuthClientProvider, TokenProvider {
  readonly #id: string;
  readonly #config: McpHttpServerConfig;
  readonly #store: McpSecureStore;
  readonly #connected: () => Promise<void>;
  #redirect: string | undefined;
  #verifier = "";
  #state = "";
  #server: ReturnType<typeof Bun.serve> | undefined;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #status: McpAuthorization | undefined;
  #latestIssuer: string | undefined;
  #discovery: OAuthDiscoveryState | undefined;
  #refreshing: Promise<string | undefined> | undefined;
  #challengeScope: string | undefined;
  #problem: McpProblem | undefined;
  #signedIn = false;
  /** The sign-in asked for client information and there was none to give. */
  #unregistered = false;

  constructor(
    id: string,
    config: McpHttpServerConfig,
    store: McpSecureStore,
    connected: () => Promise<void>,
  ) {
    this.#id = id;
    this.#config = config;
    this.#store = store;
    this.#connected = connected;
  }

  get redirectUrl(): string | undefined {
    return this.#redirect;
  }
  get clientMetadata() {
    return {
      client_name: "Flecten",
      redirect_uris: this.#redirect ? [this.#redirect] : [],
      grant_types: ["authorization_code", "refresh_token"],
      response_types: ["code"],
      token_endpoint_auth_method: "none",
      application_type: "native",
    };
  }
  saveDiscoveryState(value: OAuthDiscoveryState): void {
    this.#discovery = value;
  }
  discoveryState(): OAuthDiscoveryState | undefined {
    return this.#discovery;
  }
  state(): string {
    return this.#state;
  }
  status(): McpAuthorization | undefined {
    return this.#status;
  }
  /** Why the last sign-in the person started could not begin. */
  get problem(): McpProblem | undefined {
    return this.#problem;
  }
  /** A saved token was found or written. */
  get signedIn(): boolean {
    return this.#signedIn;
  }
  challenge(scope: string | undefined): void {
    this.#challengeScope = scope;
  }

  async clientInformation(
    ctx?: OAuthClientInformationContext,
  ): Promise<StoredOAuthClientInformation | undefined> {
    const { clientId, clientSecret } = this.#config.oauth ?? {};
    if (clientId)
      return {
        client_id: clientId,
        ...(clientSecret ? { client_secret: clientSecret } : {}),
        ...(ctx ? { issuer: ctx.issuer } : {}),
      };
    const stored = ClientSchema.safeParse(await this.#json(this.#key("client", ctx)));
    if (stored.success) {
      const uris = stored.data.redirect_uris;
      // A registration for another address would be refused, so a sign-in registers again.
      const stale = this.#server && Array.isArray(uris) && !uris.includes(this.#redirect);
      if (!stale) return stored.data;
    }
    this.#unregistered = true;
    return undefined;
  }
  async saveClientInformation(
    value: StoredOAuthClientInformation,
    ctx?: OAuthClientInformationContext,
  ): Promise<void> {
    this.#unregistered = false;
    await this.#store.set(this.#key("client", ctx), JSON.stringify(value));
  }
  async tokens(ctx?: OAuthClientInformationContext): Promise<StoredOAuthTokens | undefined> {
    const issuer = ctx?.issuer ?? this.#latestIssuer ?? (await this.#store.get("issuer"));
    if (issuer) this.#latestIssuer = issuer;
    const raw = await this.#json(`tokens.${issuer ?? ""}`);
    const parsed = TokenSchema.safeParse(raw);
    this.#signedIn = parsed.success;
    return parsed.success ? parsed.data : undefined;
  }
  async saveTokens(value: StoredOAuthTokens, ctx?: OAuthClientInformationContext): Promise<void> {
    const issuer = ctx?.issuer ?? value.issuer ?? this.#latestIssuer ?? "";
    this.#latestIssuer = issuer;
    const expiresAt =
      value.expires_in === undefined ? undefined : Date.now() + value.expires_in * 1000;
    const serialized = JSON.stringify({ ...value, expiresAt });
    this.#signedIn = true;
    if (this.#store.setMany) {
      await this.#store.setMany({ [`tokens.${issuer}`]: serialized, issuer });
      return;
    }
    await this.#store.set(`tokens.${issuer}`, serialized);
    await this.#store.set("issuer", issuer);
  }
  redirectToAuthorization(url: URL): void {
    if (
      url.protocol !== "https:" &&
      !(url.protocol === "http:" && ["127.0.0.1", "localhost", "[::1]"].includes(url.hostname))
    ) {
      throw new Error("OAuth authorization URL must use HTTPS");
    }
    this.#status = { server: this.#id, state: "pending", url: url.href };
  }
  saveCodeVerifier(value: string): void {
    this.#verifier = value;
  }
  codeVerifier(): string {
    return this.#verifier;
  }

  async getToken(): Promise<string | undefined> {
    const token = await this.tokens();
    if (!token) return undefined;
    const parsed = TokenSchema.parse(token);
    if (parsed.expiresAt !== undefined && parsed.expiresAt <= Date.now()) return this.refresh();
    return token.access_token;
  }
  refresh(): Promise<string | undefined> {
    this.#refreshing ??= this.#refresh().finally(() => {
      this.#refreshing = undefined;
    });
    return this.#refreshing;
  }
  /** Only the refresh grant: `auth()` would register a client or start a sign-in when it fails. */
  async #refresh(): Promise<string | undefined> {
    if (!(await this.tokens())?.refresh_token) return undefined;
    const info = await discoverOAuthServerInfo(this.#config.url, { fetchFn: this.#fetch });
    const metadata = info.authorizationServerMetadata;
    const issuer = metadata?.issuer ?? info.authorizationServerUrl;
    // Looked up by issuer, so a refresh token never goes to another sign-in service.
    const token = await this.tokens({ issuer });
    const client = await this.clientInformation({ issuer });
    if (!token?.refresh_token || !client) return undefined;
    const resource = await selectResourceURL(this.#config.url, this, info.resourceMetadata);
    const next = await refreshAuthorization(info.authorizationServerUrl, {
      ...(metadata ? { metadata } : {}),
      ...(resource ? { resource } : {}),
      clientInformation: client,
      refreshToken: token.refresh_token,
      fetchFn: this.#fetch,
    });
    await this.saveTokens({ ...next, issuer }, { issuer });
    return next.access_token;
  }

  /** Forgets the sign-in, then connects again without it. */
  async signOut(): Promise<void> {
    await this.forget();
    await this.#connected();
  }

  /** Deletes the saved tokens and client registration. */
  async forget(): Promise<void> {
    this.cancel();
    const issuers = new Set([this.#latestIssuer ?? "", (await this.#store.get("issuer")) ?? ""]);
    for (const issuer of issuers) {
      await this.#store.delete(`tokens.${issuer}`);
      await this.#store.delete(`client.${issuer}`);
    }
    await this.#store.delete("issuer");
    await this.#store.signedOut?.();
    this.#latestIssuer = undefined;
    this.#challengeScope = undefined;
    this.#status = undefined;
    this.#problem = undefined;
    this.#signedIn = false;
  }

  async start(): Promise<McpAuthorization> {
    this.cancel();
    this.#problem = undefined;
    this.#unregistered = false;
    this.#state = randomBytes(32).toString("base64url");
    const listen = (port: number) =>
      Bun.serve({ hostname: "127.0.0.1", port, fetch: (request) => this.#callback(request) });
    try {
      this.#server = listen(REDIRECT_PORT);
    } catch {
      // Taken by another sign-in or program.
      this.#server = listen(0);
    }
    this.#redirect = `http://127.0.0.1:${this.#server.port}/oauth/callback`;
    this.#timer = setTimeout(() => {
      this.cancel();
      this.#status = {
        server: this.#id,
        state: "error",
        error: "Authorization timed out. Sign in again.",
      };
    }, 5 * 60_000);
    this.#timer.unref?.();
    try {
      const configured = this.#config.oauth?.scopes ?? [];
      const scope = configured.length
        ? configured.join(" ")
        : computeScopeUnion(this.#challengeScope, (await this.tokens())?.scope);
      const result = await auth(this, {
        serverUrl: this.#config.url,
        ...(scope ? { scope } : {}),
        forceReauthorization: true,
        fetchFn: this.#fetch,
      });
      if (result === "AUTHORIZED") {
        this.#status = { server: this.#id, state: "authorized" };
        this.cancel();
        await this.#connected();
      }
      if (!this.#status) throw new Error("OAuth did not provide an authorization URL");
      return this.#status;
    } catch (error) {
      // Discovery worked and no client came out of it: the failure was the registration.
      const registering =
        this.#unregistered &&
        this.#discovery !== undefined &&
        mcpProblem(error, { config: this.#config }).kind !== "unreachable";
      const failure = registering ? new McpClientRegistrationError(error) : error;
      this.#problem = mcpProblem(failure, { config: this.#config });
      this.cancel();
      throw failure;
    }
  }
  cancel(): void {
    clearTimeout(this.#timer);
    this.#timer = undefined;
    this.#server?.stop(true);
    this.#server = undefined;
    this.#verifier = "";
    this.#state = "";
    this.#discovery = undefined;
  }
  #finishCallback(): void {
    clearTimeout(this.#timer);
    this.#timer = undefined;
    this.#verifier = "";
    this.#state = "";
    this.#discovery = undefined;
    const server = this.#server;
    this.#server = undefined;
    if (server) setTimeout(() => server.stop(true), 50).unref?.();
  }
  async #callback(request: Request): Promise<Response> {
    const url = new URL(request.url);
    if (url.pathname !== "/oauth/callback") return new Response("Not found", { status: 404 });
    if (!this.#state || url.searchParams.get("state") !== this.#state)
      return new Response("Invalid OAuth state", { status: 400 });
    this.#state = "";
    const code = url.searchParams.get("code");
    if (!code || url.searchParams.has("error")) {
      const reason =
        url.searchParams.get("error_description") ??
        url.searchParams.get("error") ??
        "Authorization declined";
      this.#status = { server: this.#id, state: "error", error: reason };
      this.#finishCallback();
      return failed();
    }
    try {
      const iss = url.searchParams.get("iss");
      await auth(this, {
        serverUrl: this.#config.url,
        authorizationCode: code,
        ...(iss === null ? {} : { iss }),
        fetchFn: this.#fetch,
      });
      this.#status = { server: this.#id, state: "authorized" };
      this.#finishCallback();
      void this.#connected().catch((error: unknown) => {
        this.#status = {
          server: this.#id,
          state: "error",
          error: error instanceof Error ? error.message : String(error),
        };
      });
      return page(200, "Signed in", "You can close this tab and return to Flecten.");
    } catch (error) {
      this.#status = {
        server: this.#id,
        state: "error",
        error: error instanceof Error ? error.message : String(error),
      };
      this.#finishCallback();
      return failed();
    }
  }
  readonly #fetch: NonNullable<AuthOptions["fetchFn"]> = (input, init) => {
    const targetUrl = typeof input === "string" ? new URL(input, this.#config.url) : input;
    const headers = new Headers(init?.headers);
    if (targetUrl.origin === new URL(this.#config.url).origin) {
      for (const [key, value] of Object.entries(this.#config.headers)) {
        if (!headers.has(key)) headers.set(key, value);
      }
    }
    return fetch(input, {
      ...init,
      headers,
      signal: init?.signal ?? AbortSignal.timeout(this.#config.timeoutMs),
    });
  };
  #key(kind: string, ctx?: OAuthClientInformationContext): string {
    return `${kind}.${ctx?.issuer ?? this.#latestIssuer ?? ""}`;
  }
  async #json(key: string): Promise<unknown> {
    const text = await this.#store.get(key);
    if (text === undefined) return undefined;
    try {
      return JSON.parse(text) as unknown;
    } catch {
      throw new Error("Invalid MCP OAuth credentials in secret storage");
    }
  }
}
