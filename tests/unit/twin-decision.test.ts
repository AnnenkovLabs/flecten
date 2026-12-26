import { expect, test } from "bun:test";
import { TwinDecisionSchema } from "../../shared/twin";

test("One chat uses at most three types and four subtypes", () => {
  const decide = (areas: unknown) =>
    TwinDecisionSchema.safeParse({
      verdict: "pass",
      voice: "",
      instructions: "",
      entryIds: [],
      emotion: "calm",
      areas,
      usage: { input: 0, output: 0, cached: 0 },
      provider: "p",
      model: "m",
    }).success;
  const sub = (type: string, subtype: string) => ({ type, subtype });
  expect(decide([sub("a", "1"), sub("a", "2"), sub("b", "3"), sub("c", "4")])).toBe(true);
  expect(decide([{ type: "a" }, { type: "b" }, { type: "c" }, { type: "d" }])).toBe(false);
  expect(decide(["1", "2", "3", "4", "5"].map((name) => sub("a", name)))).toBe(false);
});
