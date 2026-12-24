import { expect, test } from "bun:test";
import { createAgent } from "./agent";
import { fakeTransport } from "./fake";
import type { Step } from "./fake-script";

async function open(script: readonly Step[] = []) {
  const values = new Map<string, string>();
  const transport = fakeTransport(script);
  const agent = createAgent(transport, {
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => void values.set(key, value),
  });
  await agent.start();
  return { agent, sent: transport.sent };
}

test("opening the workspace reads the model name and levels", async () => {
  const { agent } = await open();
  expect(agent.setup()).toMatchObject({
    modelName: "Claude Opus 5.6",
    levels: ["auto", "low", "medium", "high", "max"],
  });
});

test("switching models sends the nearest available level", async () => {
  const { agent, sent } = await open();
  await agent.setLevel("max");
  await agent.setModel("anthropic", "claude-sonnet-5.6");
  expect(sent.filter(({ type }) => type === "model.set").at(-1)).toMatchObject({
    sessionId: agent.current().chat,
    model: "claude-sonnet-5.6",
    reasoning: "high",
  });
  expect(agent.setup()?.level).toBe("high");
});

test("a run sends the selected difficulty", async () => {
  const { agent, sent } = await open();
  agent.setDifficulty("flash");
  await agent.send("Check the storefront", false);
  expect(sent.find(({ type }) => type === "run")).toMatchObject({ difficulty: "flash" });
});

test("chat search returns the seven remaining rows on the second page", async () => {
  const { agent } = await open();
  const page = await agent.findChats("", 20);
  expect(page.chats).toHaveLength(7);
  expect(page.more).toBe(false);
});

test("a non-dangerous approval can be allowed for the chat", async () => {
  const { agent, sent } = await open([
    { until: "run" },
    {
      wait: 0,
      message: {
        type: "approval.requested",
        approval: { id: "ap_test", action: "read", tool: "read", target: "README.md" },
      },
    },
    { until: "approval.respond" },
  ]);
  const answered = Promise.withResolvers<void>();
  agent.on((event) => {
    if (event.type !== "card") return;
    agent.answer(event.card.id, { id: "allow_session" }).then(answered.resolve, answered.reject);
  });
  await agent.send("Read the README", false);
  await answered.promise;
  expect(sent.find(({ type }) => type === "approval.respond")).toMatchObject({
    id: "ap_test",
    decision: "allow_session",
  });
});
