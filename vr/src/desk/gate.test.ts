import { expect, test } from "bun:test";
import { createGate } from "./gate";

test("a held request is sent once, after the round, also when the round is stopped or fails", async () => {
  for (const settle of ["resolve", "reject"] as const) {
    const round = Promise.withResolvers<{ completed: boolean }>();
    let rounds = 0;
    const sent: string[] = [];
    const gate = createGate(
      () => (rounds++, round.promise),
      (text) => sent.push(text),
    );
    gate.add("make it fast", true);
    gate.add("and test it", true);
    gate.replace("make it faster\nand test it");
    expect(sent).toEqual([]);
    if (settle === "resolve") round.resolve({ completed: false });
    else round.reject(new Error("no room to squat"));
    await round.promise.catch(() => {});
    await Bun.sleep(0);
    expect({ rounds, sent, held: gate.held }).toEqual({
      rounds: 1,
      sent: ["make it faster\nand test it"],
      held: undefined,
    });
  }
});
