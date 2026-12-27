import { expect, test } from "bun:test";
import type { AgentEvent } from "../contracts";
import { createAgent } from "./agent";
import { fakeTransport } from "./fake";

test("a computer that was off is tried again, and a project that fails keeps the old one", async () => {
  const fake = fakeTransport([]);
  let off = true;
  let broken = false;
  const agent = createAgent(
    {
      ...fake,
      paired: async () => {
        if (off) throw new Error("unreachable");
        return true;
      },
      connect: async (project, handlers) => {
        if (broken) throw new Error("folder is gone");
        return fake.connect(project, handlers);
      },
    },
    undefined,
  );
  const states: string[] = [];
  const online = Promise.withResolvers<void>();
  agent.on((event: AgentEvent) => {
    if (event.type !== "connection") return;
    states.push(event.state);
    if (event.state === "online") online.resolve();
  });
  await agent.start();
  expect(states).toEqual(["connecting", "offline"]);
  off = false;
  await online.promise;
  await Bun.sleep(5);
  const { project } = agent.current();
  broken = true;
  const other = (await agent.projects()).find((one) => one.path !== project?.path)!;
  await expect(agent.open(other.path)).rejects.toThrow("folder is gone");
  expect(agent.current().project).toEqual(project!);
  await agent.send("Fix it", false);
  expect(fake.sent.at(-1)?.type).toBe("run");
});
