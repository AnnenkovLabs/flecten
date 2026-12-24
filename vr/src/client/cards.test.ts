import { expect, test } from "bun:test";
import type { AgentEvent, Card } from "../contracts";
import { createAgent } from "./agent";
import { fakeTransport } from "./fake";
import { collectMaterials } from "./materials";

test("a whole session: cards, answers, tests, and what the table may show", async () => {
  const transport = fakeTransport(undefined, 200);
  const agent = createAgent(transport, undefined);
  const events: AgentEvent[] = [];
  const cards: Card[] = [];
  let asked = false;
  const done = Promise.withResolvers<void>();
  agent.on((event) => {
    events.push(event);
    if (event.type === "card") {
      cards.push(event.card);
      void agent.answer(event.card.id, { id: event.card.kind === "approval" ? "allow" : "0" });
    }
    if (
      event.type === "phase" &&
      event.phase === "idle" &&
      !asked &&
      events.some((one) => one.type === "sentence")
    ) {
      asked = true;
      void agent.send("make it fast", true);
    }
    if (event.type === "finished") done.resolve();
  });
  await agent.start();
  await done.promise;

  expect(cards.map((card) => [card.kind, card.dangerous ?? false])).toEqual([
    ["approval", true],
    ["question", false],
  ]);
  expect(cards[0]!.choices.map((choice) => choice.id)).toEqual(["allow", "deny"]);
  expect(cards[1]!.choices[0]!.label).toBe("No, confirm later");
  expect(transport.sent.find((command) => command.type === "run")).toMatchObject({
    surface: "vr",
    voiceShare: 100,
  });
  expect(transport.sent.find((command) => command.type === "approval.respond")).toMatchObject({
    id: "ap1",
    decision: "allow_once",
  });
  expect(transport.sent.find((command) => command.type === "question.respond")).toMatchObject({
    answers: [{ id: "a", values: ["No, confirm later (recommended)"] }],
  });
  expect(events.flatMap((event) => (event.type === "tests" ? [event.passed] : []))).toEqual([
    false,
    true,
  ]);
  expect(
    events
      .filter((event) => event.type === "sentence")
      .map((event) => (event as { text: string }).text),
  ).toEqual([
    "Hi.",
    "The shop is open on your computer.",
    "I will look at why the payment page waits.",
    "Payment no longer waits for the bank.",
    "The page answers in 0.1 seconds, and all tests pass.",
  ]);
  const answers = events.filter((event) => event.type === "answer");
  const { turn } = answers.at(-1) as { turn: string };
  expect(agent.changes().map((change) => change.path)).toEqual([
    "src/shop/checkout.ts",
    "src/shop/queue.ts",
  ]);
  expect(collectMaterials(turn).description).toContain("## checkout.ts\n\nBefore:");
});
