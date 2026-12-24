import { expect, test } from "bun:test";
import { createAgent } from "./agent";
import { fakeTransport } from "./fake";

test("hurry said while nothing runs opens the next request, once", async () => {
  const transport = fakeTransport([]);
  const agent = createAgent(transport, undefined);
  await agent.start();
  await agent.hurry("Hurry.");
  await agent.send("Fix it", false);
  await agent.send("And this", false);
  const prompts = transport.sent.filter((one) => one.type === "run").map((one) => one.prompt);
  expect(prompts).toEqual(["Hurry.\n\nFix it", "And this"]);
});
