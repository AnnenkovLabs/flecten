import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createHandlers } from "../../src/app/server-handlers";
import { createAppService } from "../../src/app/service";
import { HarnessConfigSchema } from "../../src/config/schema";
import { setSecretBackend } from "../../src/config/secrets";
import type { Message } from "../../src/core/types";
import { chatGptPool } from "../../src/providers/chatgpt/pool";
import { readAccounts, updateAccounts } from "../../src/providers/chatgpt/store";
import { resetRateLimits } from "../../src/providers/rate-limit";
import { createProvider } from "../../src/providers/registry";
import type { ModelEvent } from "../../src/providers/types";

const cleanups: (() => Promise<unknown>)[] = [];
beforeEach(() => {
  setSecretBackend("file");
  resetRateLimits();
});
afterEach(async () => {
  for (const cleanup of cleanups.splice(0).reverse()) await cleanup();
  setSecretBackend(undefined);
});

const jwt = (payload: object) =>
  `h.${Buffer.from(JSON.stringify(payload)).toString("base64url")}.s`;
const inSeconds = (seconds: number) => Math.floor(Date.now() / 1_000) + seconds;

function account(name: string) {
  return {
    id: `acct-${name}:user-${name}`,
    accountId: `acct-${name}`,
    email: `${name}@example.test`,
    plan: "plus",
    accessToken: `access-${name}`,
    refreshToken: `refresh-${name}`,
    expiresAt: Date.now() + 3_600_000,
  };
}

const RENEWED = jwt({ exp: inSeconds(3600) });

const MODEL = {
  slug: "gpt-test",
  display_name: "GPT Test",
  context_window: 200_000,
  supported_reasoning_levels: [{ effort: "low" }, { effort: "high" }],
  input_modalities: ["text", "image"],
  visibility: "list",
  priority: 1,
  supports_reasoning_effort_updates: true,
};

interface Seen {
  account: string;
  headers: Headers;
  body: Record<string, unknown> & { input: Record<string, unknown>[] };
}

const sse = (...events: object[]) =>
  new Response(events.map((event) => `data: ${JSON.stringify(event)}\n\n`).join(""), {
    headers: { "content-type": "text/event-stream" },
  });

const answer = () =>
  sse(
    {
      type: "response.output_item.done",
      item: { type: "reasoning", id: "rs_1", encrypted_content: "sealed", summary: [] },
    },
    { type: "response.output_text.delta", delta: "done" },
    {
      type: "response.output_item.done",
      item: {
        type: "message",
        id: "msg_1",
        role: "assistant",
        content: [{ type: "output_text", text: "done" }],
      },
    },
    { type: "response.completed", response: { status: "completed" } },
  );

const usageLimit = (resetsAt: number) =>
  Response.json(
    { error: { type: "usage_limit_reached", message: "limit reached", resets_at: resetsAt } },
    { status: 429 },
  );

/** A local stand-in for both ChatGPT hosts and a temp settings directory. */
async function fake(respond: (seen: Seen) => Response = answer) {
  const seen: Seen[] = [];
  const server = Bun.serve({
    port: 0,
    async fetch(request) {
      const path = new URL(request.url).pathname;
      if (path === "/oauth/token") {
        if (request.headers.get("content-type")?.includes("json")) {
          return Response.json({ access_token: RENEWED, refresh_token: "refresh-a-2" });
        }
        const form = new URLSearchParams(await request.text());
        expect(form.get("grant_type")).toBe("authorization_code");
        expect(form.get("code_verifier")).toBeTruthy();
        const auth = { chatgpt_account_id: "acct-a", chatgpt_user_id: "user-a" };
        return Response.json({
          id_token: jwt({ email: "a@example.test", "https://api.openai.com/auth": auth }),
          access_token: jwt({ exp: inSeconds(3600) }),
          refresh_token: "refresh-a",
        });
      }
      if (path === "/api/wham/usage") return Response.json({ plan_type: "plus", rate_limit: null });
      if (path === "/api/codex/models") return Response.json({ models: [MODEL, { slug: 1 }] });
      if (path === "/api/transcribe") {
        // The raw body: Bun's own form parser renames audio/webm by the file extension.
        const raw = await request.text();
        expect(raw.split("Content-Disposition:")).toHaveLength(2);
        expect(raw).toContain('name="file"; filename="audio.webm"\r\nContent-Type: audio/webm\r\n');
        return Response.json({ text: raw.includes("\r\nspeech\r\n") ? "heard speech" : raw });
      }
      const call: Seen = {
        account: request.headers.get("chatgpt-account-id") ?? "",
        headers: request.headers,
        body: (await request.json()) as Seen["body"],
      };
      seen.push(call);
      return respond(call);
    },
  });
  cleanups.push(async () => server.stop(true));
  const cwd = await mkdtemp(join(tmpdir(), "flecten-chatgpt-"));
  cleanups.push(() => rm(cwd, { recursive: true, force: true }));
  const origin = server.url.origin;
  const open = () => chatGptPool.open(cwd, { auth: origin, api: `${origin}/api` });
  // The pool is module wide: leave no test tokens in it for the redaction of later tests.
  cleanups.push(() => chatGptPool.clear());
  return { cwd, seen, open };
}

const config = HarnessConfigSchema.parse({
  provider: "chatgpt",
  model: "gpt-test",
  providers: {
    chatgpt: {
      protocol: "openai-responses",
      baseUrl: "https://chatgpt.com/backend-api/codex",
      signIn: "chatgpt",
      transport: { retries: 0 },
      models: {
        "gpt-test": {
          reasoning: true,
          reasoningLevels: ["low", "high"],
          promptCache: true,
          compat: { effortUpdates: true },
        },
      },
    },
  },
});

async function twoAccounts(respond?: (seen: Seen) => Response) {
  const context = await fake(respond);
  await context.open();
  await chatGptPool.add(account("a"));
  await chatGptPool.add(account("b"));
  return context;
}

async function run(messages: Message[], reasoning: "low" | "high" = "low") {
  const events: ModelEvent[] = [];
  const stream = createProvider(config).provider.stream(
    {
      model: "gpt-test",
      system: "system",
      messages,
      tools: [],
      maxTokens: 1_000,
      reasoning,
      promptCacheKey: "chat-1",
    },
    new AbortController().signal,
  );
  for await (const event of stream) events.push(event);
  return events;
}

const user = (content: string, effort: "low" | "high" = "low") =>
  ({ role: "user", content, effort }) as Message;

const assistantOf = (owner: string) =>
  ({
    role: "assistant",
    content: "earlier",
    toolCalls: [],
    providerData: {
      kind: "openai-responses",
      account: owner,
      items: [
        { type: "reasoning", id: "rs_0", encrypted_content: "sealed" },
        { type: "message", id: "msg_0", role: "assistant", content: [] },
      ],
    },
  }) as unknown as Message;

const text = (events: ModelEvent[]) =>
  events.flatMap((event) => (event.type === "text" ? [event.delta] : [])).join("");

describe("ChatGPT accounts", () => {
  test("a browser sign-in stores the account and adds a usable provider", async () => {
    const context = await fake();
    await Bun.write(
      join(context.cwd, "flecten.config.json"),
      JSON.stringify({
        useDefaults: false,
        provider: "keyless",
        model: "m",
        providers: {
          keyless: {
            protocol: "openai-chat",
            baseUrl: "http://127.0.0.1:1/v1",
            apiKeyEnv: "FLECTEN_TEST_NO_SUCH_KEY",
            models: { m: {} },
          },
        },
        catalog: { autoRefresh: false },
      }),
    );
    const app = await createAppService(context.cwd);
    cleanups.push(() => app.dispose());
    await context.open();
    const handlers = createHandlers(app, () => undefined);

    const started = (await handlers["chatgpt.login"]({ type: "chatgpt.login" })) as {
      chatgpt: { login: { state: string; url: string } };
    };
    expect(started.chatgpt.login.state).toBe("pending");
    const url = new URL(started.chatgpt.login.url);
    const callback = url.searchParams.get("redirect_uri") ?? "";
    expect((await fetch(`${callback}?code=c&state=wrong`)).status).toBe(400);
    expect(chatGptPool.state().accounts).toEqual([]);
    const state = url.searchParams.get("state");
    expect((await fetch(`${callback}?code=c&state=${state}`)).status).toBe(200);
    for (let i = 0; i < 200 && chatGptPool.state().login.state === "pending"; i++) {
      await Bun.sleep(10);
    }

    expect(chatGptPool.state().login).toEqual({ state: "idle" });
    expect(chatGptPool.state().accounts).toMatchObject([
      { id: "acct-a:user-a", email: "a@example.test", state: "ready" },
    ]);
    const saved = app.settings().config;
    expect(saved.provider).toBe("chatgpt");
    expect(saved.model).toBe("gpt-test");
    expect(saved.voice?.provider).toBe("chatgpt");
    expect(saved.providers.chatgpt).toMatchObject({ signIn: "chatgpt", name: "ChatGPT" });
    expect(app.info().providers.find((p) => p.id === "chatgpt")?.apiKeySet).toBe(true);
    expect(JSON.stringify(app.settings())).not.toContain("refresh-a");
  });

  test("a usage limit moves the same request to the next account, which then stays", async () => {
    const context = await twoAccounts((call) =>
      call.account === "acct-a" ? usageLimit(inSeconds(600)) : answer(),
    );
    const history = [user("one"), assistantOf("acct-a:user-a"), user("two")];
    expect(text(await run(history))).toBe("done");
    expect(text(await run(history))).toBe("done");
    expect(context.seen.map((call) => call.account)).toEqual(["acct-a", "acct-b", "acct-b"]);
    const sent = context.seen[1]?.body;
    expect(sent?.input.some((item) => item.type === "reasoning" || "id" in item)).toBe(false);
    expect(sent).not.toHaveProperty("max_output_tokens");
    expect(context.seen[1]?.headers.get("session-id")).toBe("chat-1");
    expect(chatGptPool.state()).toMatchObject({
      activeId: "acct-b:user-b",
      accounts: [{ state: "limited" }, { state: "ready" }],
    });
  });

  test("the same limit inside the stream switches too", async () => {
    const context = await twoAccounts((call) =>
      call.account === "acct-a"
        ? sse({
            type: "response.failed",
            response: {
              error: {
                code: "usage_limit_reached",
                message: "limit reached",
                resets_at: inSeconds(600),
              },
            },
          })
        : answer(),
    );
    expect(text(await run([user("one")]))).toBe("done");
    expect(context.seen.map((call) => call.account)).toEqual(["acct-a", "acct-b"]);
  });

  test("a refused account is left for one that another process signed in", async () => {
    const context = await fake((call) =>
      call.account === "acct-a" ? Response.json({}, { status: 403 }) : answer(),
    );
    await context.open();
    await chatGptPool.add(account("a"));
    await updateAccounts(context.cwd, (stored) => void stored.accounts.push(account("b")));
    expect(text(await run([user("one")]))).toBe("done");
    expect(text(await run([user("two")]))).toBe("done");
    expect(context.seen.map((call) => call.account)).toEqual(["acct-a", "acct-b", "acct-b"]);
  });

  test("priorities decide who serves, and a burn-first account comes back after its limit", async () => {
    const context = await twoAccounts();
    const [a, b] = ["acct-a:user-a", "acct-b:user-b"] as const;
    await chatGptPool.prioritize(b, "burn_first");
    await run([user("one")]);
    chatGptPool.limit(b, Date.now() + 40, "five_hour");
    await run([user("two")]);
    await Bun.sleep(50);
    await run([user("three")]);
    await chatGptPool.prioritize(b, "preserve");
    await run([user("four")]);
    await chatGptPool.add(account("b"));
    expect(context.seen.map((call) => call.account)).toEqual([
      "acct-b",
      "acct-a",
      "acct-b",
      "acct-a",
    ]);
    expect(chatGptPool.state()).toMatchObject({
      activeId: a,
      accounts: [{ priority: "normal" }, { priority: "preserve" }],
    });
  });

  test("a 401 renews the token once and stores the rotated one", async () => {
    const context = await twoAccounts((call) =>
      call.headers.get("authorization") === "Bearer access-a"
        ? Response.json({ error: { message: "expired" } }, { status: 401 })
        : answer(),
    );
    expect(text(await run([user("one")]))).toBe("done");
    expect(context.seen.map((call) => call.headers.get("authorization"))).toEqual([
      "Bearer access-a",
      `Bearer ${RENEWED}`,
    ]);
    expect((await readAccounts(context.cwd)).accounts[0]?.refreshToken).toBe("refresh-a-2");
  });

  test("with every account limited the error carries the earliest reset", async () => {
    const later = inSeconds(7_200);
    const sooner = inSeconds(3_600);
    const context = await twoAccounts((call) =>
      usageLimit(call.account === "acct-a" ? later : sooner),
    );
    await expect(run([user("one")])).rejects.toMatchObject({
      status: 429,
      limitKind: "five_hour",
      resetAt: sooner * 1_000,
    });
    await expect(run([user("one")])).rejects.toMatchObject({ requested: false });
    expect(context.seen).toHaveLength(2);
  });

  test("a new reasoning level keeps the cached prefix", async () => {
    const context = await twoAccounts();
    const first = user("one");
    const reply = await run([first]);
    const data = reply.flatMap((event) => (event.type === "provider_data" ? [event.data] : []));
    const assistant = {
      role: "assistant",
      content: "done",
      toolCalls: [],
      providerData: data[0],
    } as unknown as Message;
    await run([first, assistant, user("two", "high")], "high");
    const [before, after] = context.seen.map((call) => call.body);
    expect(after?.prompt_cache_key).toBe("chat-1");
    expect(after?.prompt_cache_key).toBe(before?.prompt_cache_key);
    expect(after?.reasoning).toEqual(before?.reasoning);
    const prefix = before?.input ?? [];
    expect(JSON.stringify(after?.input.slice(0, prefix.length))).toBe(JSON.stringify(prefix));
    expect(after?.input.some((item) => item.type === "reasoning")).toBe(true);
    expect(after?.input.at(-2)).toEqual({
      type: "configuration_update",
      reasoning: { effort: "high" },
    });
  });

  test("dictation sends only the recording to ChatGPT", async () => {
    const context = await fake();
    await Bun.write(
      join(context.cwd, "flecten.config.json"),
      JSON.stringify({
        ...config,
        useDefaults: false,
        voice: { provider: "chatgpt" },
        catalog: { autoRefresh: false },
      }),
    );
    const app = await createAppService(context.cwd);
    cleanups.push(() => app.dispose());
    await context.open();
    await chatGptPool.add(account("a"));
    const handlers = createHandlers(app, () => undefined);
    expect(await handlers["voice.status"]({ type: "voice.status" })).toMatchObject({
      voice: { providerId: "chatgpt", model: "ChatGPT" },
    });
    expect(
      await handlers["voice.transcribe"]({
        type: "voice.transcribe",
        id: crypto.randomUUID(),
        mimeType: "audio/webm;codecs=opus",
        audio: Buffer.from("speech").toString("base64"),
      }),
    ).toEqual({ text: "heard speech" });
  });
});
