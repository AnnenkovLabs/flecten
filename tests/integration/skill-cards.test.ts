import { afterEach, expect, test } from "bun:test";
import { mkdir, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { SkillCardsSnapshot } from "../../shared/skills";
import { extensionHandlers } from "../../src/app/extension-handlers";
import { discoverAppSkills } from "../../src/app/extensions";
import { createAppService } from "../../src/app/service";
import { defaultConfig } from "../../src/config/defaults";
import { ProviderConfigSchema } from "../../src/config/schema";
import { renderSkillCatalog } from "../../src/skills/catalog";

const cleanup: Array<() => unknown> = [];
afterEach(async () => {
  for (const step of cleanup.splice(0).reverse()) await step();
});

interface CardRequest {
  messages: Array<{ role: string; content: string }>;
  reasoning_effort?: string;
}

const card = (name: string) =>
  JSON.stringify({
    situations: [`Work that needs ${name}`],
    changes: `Adds ${name}.`,
    notFor: [],
    closest: [
      { skill: name === "alpha" ? "beta" : "alpha", difference: "Other work." },
      { skill: "invented", difference: "Does not exist." },
    ],
    when: `Use when ${name} is needed.`,
  });

async function setup(
  respond: (name: string, request: CardRequest) => Promise<string | Response> | string | Response,
) {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-skill-cards-"));
  cleanup.push(() => rm(cwd, { recursive: true, force: true }));
  const previous = process.env.FLECTEN_STATE_DIR;
  process.env.FLECTEN_STATE_DIR = join(cwd, "state");
  cleanup.push(() => {
    if (previous === undefined) delete process.env.FLECTEN_STATE_DIR;
    else process.env.FLECTEN_STATE_DIR = previous;
  });
  const write = async (name: string, body: string) => {
    await mkdir(join(cwd, ".flecten/skills", name), { recursive: true });
    await Bun.write(
      join(cwd, ".flecten/skills", name, "SKILL.md"),
      `---\nname: ${name}\ndescription: About ${name}\n---\n${body}`,
    );
  };
  await write("alpha", "Alpha body");
  await write("beta", "Beta body");
  const requests: CardRequest[] = [];
  const server = Bun.serve({
    port: 0,
    async fetch(request) {
      const body = (await request.json()) as CardRequest;
      requests.push(body);
      const name = body.messages.at(-1)?.content.includes("Alpha body") ? "alpha" : "beta";
      const content = await respond(name, body);
      if (content instanceof Response) return content;
      const chunk = {
        choices: [{ index: 0, delta: { content }, finish_reason: "stop" }],
        usage: { prompt_tokens: 100, completion_tokens: 10 },
      };
      return new Response(`data: ${JSON.stringify(chunk)}\n\ndata: [DONE]\n\n`, {
        headers: { "content-type": "text/event-stream" },
      });
    },
  });
  cleanup.push(() => server.stop(true));
  const config = defaultConfig();
  config.provider = "local";
  config.model = "test";
  config.providers = {
    local: ProviderConfigSchema.parse({
      protocol: "openai-chat",
      baseUrl: server.url.href,
      models: { test: { context: 65_536, output: 1024, tools: true, reasoning: true } },
    }),
  };
  config.skills = { sources: ["project-flecten"], builtin: true };
  config.catalog.autoRefresh = false;
  await Bun.write(join(cwd, "flecten.config.json"), JSON.stringify(config));
  const service = await createAppService(cwd);
  cleanup.push(() => service.dispose());
  await service.acceptTrust();
  const handlers = extensionHandlers(service);
  const send = async (
    type: "skills.cards" | "skills.cards.write" | "skills.cards.cancel",
    extra = {},
  ) => {
    const reply = (await handlers[type]({ type, ...extra } as never)) as {
      skillCards: SkillCardsSnapshot;
    };
    return reply.skillCards;
  };
  const settled = async () => {
    for (let attempt = 0; attempt < 400; attempt++) {
      const snapshot = await send("skills.cards");
      if (snapshot.state !== "writing") return snapshot;
      await Bun.sleep(5);
    }
    throw new Error("the job did not finish");
  };
  return { cwd, config, requests, send, settled, write, service };
}

const model = { provider: "local", model: "test", reasoning: "low" };

test("writes a card per installed skill with the chosen model, and an edited skill needs a new one", async () => {
  const h = await setup(card);
  expect(await h.send("skills.cards")).toMatchObject({
    enabled: true,
    state: "idle",
    ready: [],
    missing: ["alpha", "beta"],
  });

  expect((await h.send("skills.cards.write", { model })).state).toBe("writing");
  const done = await h.settled();
  expect(done).toMatchObject({ state: "idle", missing: [], failed: [], model });
  expect(done.progress).toEqual({ total: 2, done: 2 });
  expect(done.usage).toMatchObject({ input: 200, output: 20 });
  expect(done.ready.map(({ name }) => name)).toEqual(["alpha", "beta"]);
  // From here on agents read the line instead of the author's description.
  const { skills, moments } = await discoverAppSkills(h.cwd, h.config, h.cwd);
  expect(renderSkillCatalog(skills, moments)).toContain("- `alpha`: Use when alpha is needed.");
  // A card may compare only with skills that exist.
  expect(done.ready[0]?.card.closest.map(({ skill }) => skill)).toEqual(["beta"]);
  expect(h.requests[0]?.reasoning_effort).toBe("low");
  // Every card shares one cacheable prefix.
  expect(h.requests[0]?.messages[0]).toEqual(h.requests[1]?.messages[0] as never);

  await h.write("beta", "Beta body, edited");
  await h.service.reloadSkills();
  expect(await h.send("skills.cards")).toMatchObject({ missing: ["beta"] });
  await h.send("skills.cards.write", { model });
  expect((await h.settled()).missing).toEqual([]);
  expect(h.requests).toHaveLength(3);
});

test("keeps finished cards when one fails or the user cancels", async () => {
  const failing = await setup((name) => (name === "beta" ? "not json" : card(name)));
  await failing.send("skills.cards.write", { model });
  const failed = await failing.settled();
  expect(failed).toMatchObject({ state: "error", missing: ["beta"], failed: [{ name: "beta" }] });
  expect(failed.ready.map(({ name }) => name)).toEqual(["alpha"]);

  const held = Promise.withResolvers<string>();
  cleanup.push(() => held.resolve("{}"));
  const cancelled = await setup((name) => (name === "beta" ? held.promise : card(name)));
  await cancelled.send("skills.cards.write", { model });
  while (cancelled.requests.length < 2) await Bun.sleep(5);
  await expect(cancelled.send("skills.cards.write", { model })).rejects.toThrow("already");
  expect(await cancelled.send("skills.cards.cancel")).toMatchObject({
    state: "cancelled",
    missing: ["beta"],
    failed: [],
  });
  await expect(
    cancelled.send("skills.cards.write", { model: { provider: "local", model: "unknown" } }),
  ).rejects.toThrow();
});

test("starts the other cards with the first answer's first token and waits out a request limit", async () => {
  let betaRequests = 0;
  let firstToken = false;
  let warmed = false;
  const beta = Promise.withResolvers<void>();
  const h = await setup((name) => {
    if (name === "beta") {
      betaRequests += 1;
      if (betaRequests === 1) warmed = firstToken;
      beta.resolve();
      return betaRequests <= 3
        ? new Response("slow down", { status: 429, headers: { "retry-after": "0" } })
        : card(name);
    }
    const chunk = (content: string, finish_reason: string | null) =>
      `data: ${JSON.stringify({ choices: [{ index: 0, delta: { content }, finish_reason }] })}\n\n`;
    const text = card(name);
    return new Response(
      (async function* () {
        await Bun.sleep(100);
        firstToken = true;
        yield chunk(text.slice(0, 5), null);
        // Finishes only once the other card is being written.
        await beta.promise;
        yield `${chunk(text.slice(5), "stop")}data: [DONE]\n\n`;
      })() as unknown as BodyInit,
      { headers: { "content-type": "text/event-stream" } },
    );
  });
  await h.send("skills.cards.write", { model });
  const deadline = Date.now() + 8_000;
  let done = await h.send("skills.cards");
  while (done.state === "writing" && Date.now() < deadline) {
    await Bun.sleep(20);
    done = await h.send("skills.cards");
  }
  expect(done).toMatchObject({ state: "idle", missing: [], failed: [] });
  expect(warmed).toBe(true);
  // Two first requests, two transport retries, and one more after the wait.
  expect(h.requests).toHaveLength(5);
}, 15_000);
