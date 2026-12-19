import { afterEach, expect, test } from "bun:test";
import { mkdir, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createAppService } from "../../src/app/service";
import { defaultConfig } from "../../src/config/defaults";
import { ProviderConfigSchema } from "../../src/config/schema";
import type { Event } from "../../src/core/types";

interface ChatRequest {
  messages: Array<{ role: string; content: unknown }>;
  tools?: Array<{ function: { name: string } }>;
}

const BODY = "Run `deploy --dry-run` first.\n\nThen check the canary for ten minutes.";
const cleanup: Array<() => unknown> = [];
afterEach(async () => {
  for (const step of cleanup.splice(0).reverse()) await step();
});

function stream(delta: Record<string, unknown>, finish: string): Response {
  const chunk = { choices: [{ index: 0, delta, finish_reason: finish }] };
  return new Response(`data: ${JSON.stringify(chunk)}\n\ndata: [DONE]\n\n`, {
    headers: { "content-type": "text/event-stream" },
  });
}
const say = (content: string) => stream({ content }, "stop");
const call = (name: string, args: unknown) =>
  stream(
    {
      tool_calls: [
        {
          index: 0,
          id: `call-${crypto.randomUUID()}`,
          type: "function",
          function: { name, arguments: JSON.stringify(args) },
        },
      ],
    },
    "tool_calls",
  );
const system = (request: ChatRequest) => String(request.messages[0]?.content);
const hasTool = (request: ChatRequest, name: string) =>
  request.tools?.some((tool) => tool.function.name === name) ?? false;
const texts = (request: ChatRequest) =>
  request.messages.slice(1).map((message) => JSON.stringify(message.content ?? ""));

async function until(check: () => boolean): Promise<void> {
  const deadline = Date.now() + 8000;
  while (!check()) {
    if (Date.now() > deadline) throw new Error("condition timed out");
    await Bun.sleep(10);
  }
}

async function app(
  conversation: boolean,
  respond: (
    role: "scout" | "talker" | "agent",
    request: ChatRequest,
  ) => Response | Promise<Response>,
) {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-skill-scout-"));
  cleanup.push(() => rm(cwd, { recursive: true, force: true }));
  await mkdir(join(cwd, ".flecten/skills/release"), { recursive: true });
  await Bun.write(
    join(cwd, ".flecten/skills/release/SKILL.md"),
    `---\nname: release\ndescription: Ship a new version\nallowed-tools: read\n---\n${BODY}\n`,
  );
  const server = Bun.serve({
    port: 0,
    async fetch(request) {
      const body = (await request.json()) as ChatRequest;
      const role = system(body).startsWith("# Skill Scout")
        ? "scout"
        : hasTool(body, "worker")
          ? "talker"
          : "agent";
      return respond(role, body);
    },
  });
  cleanup.push(() => server.stop(true));
  const config = defaultConfig();
  config.conversation = { enabled: conversation };
  config.provider = "local";
  config.model = "test";
  config.providers = {
    local: ProviderConfigSchema.parse({
      protocol: "openai-chat",
      baseUrl: server.url.href,
      models: { test: { context: 65_536, output: 1024, tools: true, reasoning: false } },
    }),
  };
  config.skills = { sources: ["project-flecten"], builtin: false };
  config.catalog.autoRefresh = false;
  config.sandbox = { ...config.sandbox, enabled: false } as typeof config.sandbox;
  config.permissions = { ...config.permissions, shell: "allow" } as typeof config.permissions;
  await Bun.write(join(cwd, "flecten.config.json"), JSON.stringify(config));
  const service = await createAppService(cwd);
  cleanup.push(() => service.dispose());
  await service.acceptTrust();
  const events: Event[] = [];
  service.session.subscribe((event) => events.push(event));
  return { cwd, service, events };
}

const choose = JSON.stringify({
  candidates: [{ skill: "release", reason: "The user wants to ship a version.", apply: true }],
});

test("a skill chosen while the Talker writes the brief is in the Worker's first request", async () => {
  const requests: Record<"scout" | "talker" | "agent", ChatRequest[]> = {
    scout: [],
    talker: [],
    agent: [],
  };
  const chosen = Promise.withResolvers<void>();
  const h = await app(true, async (role, request) => {
    requests[role].push(request);
    if (role === "scout") {
      setTimeout(chosen.resolve, 50);
      return say(choose);
    }
    if (role === "agent") return say("<summary>Shipped.</summary>");
    if (requests.talker.length > 1) return say("Started.");
    await chosen.promise;
    return call("worker", { operation: "start", task: "Ship version 2 of the project." });
  });
  await h.service.session.send({ type: "run", prompt: "выкати вторую версию" });
  await until(() => requests.agent.length > 0);

  const worker = requests.agent[0] as ChatRequest;
  const messages = texts(worker);
  const task = messages.findIndex((text) => text.includes("Ship version 2 of the project."));
  const knowledge = messages.findIndex((text) => text.includes("Working knowledge for this task"));
  expect(task).toBeGreaterThanOrEqual(0);
  expect(knowledge).toBeGreaterThanOrEqual(task);
  expect(messages[knowledge]).toContain(JSON.stringify(BODY).slice(1, -1));
  expect(worker.messages.some((message) => message.role === "tool")).toBe(false);
  // The Worker can also see and load skills itself.
  expect(system(worker)).toContain("- `release`: Ship a new version");
  expect(hasTool(worker, "skill")).toBe(true);

  // The choice saw the user's own words, and the Talker's conversation was left alone.
  expect(requests.scout).toHaveLength(1);
  expect(texts(requests.scout[0] as ChatRequest).join()).toContain("выкати вторую версию");
  expect(
    requests.talker.some((request) => texts(request).join().includes("Working knowledge")),
  ).toBe(false);
});

test("a late choice reaches a running agent at its next step without changing earlier messages", async () => {
  const requests: ChatRequest[] = [];
  const chosen = Promise.withResolvers<void>();
  let scouts = 0;
  const h = await app(false, async (role, request) => {
    if (role === "scout") {
      scouts += 1;
      await chosen.promise;
      return say(choose);
    }
    requests.push(request);
    if (requests.length === 1) return call("bash", { command: "printf one" });
    if (requests.length === 2) {
      chosen.resolve();
      await Bun.sleep(150);
      return call("bash", { command: "touch allowed" });
    }
    return say("<summary>Done.</summary>");
  });
  await h.service.session.send({ type: "run", prompt: "Ship it" });

  const [first, second, third] = requests as [ChatRequest, ChatRequest, ChatRequest];
  expect(scouts).toBe(1);
  expect(texts(first).join()).not.toContain("Working knowledge");
  expect(texts(second).join()).not.toContain("Working knowledge");
  expect(texts(third).join()).toContain("Working knowledge");
  expect(third.messages.slice(0, second.messages.length)).toEqual(second.messages);
  // The skill's own tool limits apply only when the model loads it deliberately.
  expect(await Bun.file(join(h.cwd, "allowed")).exists()).toBe(true);

  expect(
    h.events.flatMap((event) =>
      event.type === "notice.applied" ? (event.skillReferences ?? []).map(({ name }) => name) : [],
    ),
  ).toEqual(["release"]);
});

test("an agent can describe the know-how it lacks and receives the matching skill", async () => {
  const requests: ChatRequest[] = [];
  let scouts = 0;
  const h = await app(false, (role, request) => {
    if (role === "scout") {
      scouts += 1;
      return say(texts(request).join().includes("canary") ? choose : '{"candidates":[]}');
    }
    requests.push(request);
    if (requests.length === 1) return call("skill", { need: "How to roll out with a canary" });
    return say("<summary>Done.</summary>");
  });
  await h.service.session.send({ type: "run", prompt: "Improve the project" });
  expect(scouts).toBe(2);
  expect(h.events.find((event) => event.type === "tool.finished")).toMatchObject({
    call: { name: "skill" },
    result: { ok: true, data: { kind: "skill-need", references: [{ name: "release" }] } },
  });
  expect(texts(requests[1] as ChatRequest).join()).toContain("Then check the canary");
});
