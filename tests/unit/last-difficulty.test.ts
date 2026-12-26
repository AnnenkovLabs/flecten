import { expect, test } from "bun:test";
import { type Difficulty, lastDifficulty } from "../../shared/difficulty";

test("the last run of either role decides what a reopened chat shows", () => {
  const started = (difficulty?: Difficulty) => ({
    type: "session.started",
    ...(difficulty ? { difficulty } : {}),
  });
  expect(lastDifficulty([])).toBe("standard");
  expect(lastDifficulty([started("flash"), started()])).toBe("flash");
  expect(
    lastDifficulty([started("flash"), { type: "worker.event", event: started("cardinal") }]),
  ).toBe("cardinal");
});
