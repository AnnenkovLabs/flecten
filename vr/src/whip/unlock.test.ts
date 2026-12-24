import { expect, test } from "bun:test";
import { createUnlock } from "./unlock";

function memory() {
  const kept = new Map<string, string>();
  return {
    getItem: (key: string) => kept.get(key) ?? null,
    setItem: (key: string, value: string) => void kept.set(key, value),
  };
}

test("the whip belongs to the project it was earned in, also after a restart", () => {
  const store = memory();
  let project = "/shop";
  const unlock = createUnlock(["cat", "globe"], () => project, store);
  expect(unlock.earn()).toBe(true);
  expect(unlock.earn()).toBe(false);
  project = "/game";
  expect(unlock.owned).toBe(false);
  expect(unlock.find("cat")).toBe("secret");
  expect(unlock.find("globe")).toBe("owned");
  const again = createUnlock(["cat", "globe"], () => project, store);
  expect(again.owned).toBe(true);
  project = "/other";
  expect(again.owned).toBe(false);
});
