import { expect, test } from "bun:test";
import { createJourney, DARKEN, LIGHTEN, type Where } from "./journey";

const run = async (journey: ReturnType<typeof createJourney>, seconds: number) => {
  let dark = 0;
  for (let t = 0; t < seconds; t += 1 / 72) {
    dark = journey.update(1 / 72);
    await Promise.resolve();
  }
  return dark;
};

test("a trip darkens, does its work in the dark, arrives and lightens", async () => {
  const seen: string[] = [];
  const journey = createJourney({
    arrive: (to) => seen.push(`arrive ${to}`),
    stayed: () => seen.push("stayed"),
  });
  let finish = () => {};
  journey.go({
    to: "hall",
    lead: 0.45,
    job: () =>
      new Promise<void>((resolve) => {
        seen.push("job");
        finish = resolve;
      }),
  });
  expect(journey.go({ to: "library", lead: 0 })).toBe(false);
  expect(await run(journey, 0.4)).toBe(0);
  expect(await run(journey, 0.05 + DARKEN + 0.1)).toBe(1);
  // The view stays dark until the work is done.
  expect(await run(journey, 2)).toBe(1);
  expect(seen).toEqual(["job"]);
  finish();
  await Promise.resolve();
  await run(journey, LIGHTEN + 0.1);
  expect(seen).toEqual(["job", "arrive hall"]);
  expect(journey.at).toBe("hall");
  expect(journey.moving).toBe(false);
});

test("work that fails leaves the person where they were, and another trip can start", async () => {
  const places: Where[] = [];
  const errors: unknown[] = [];
  let stayed = 0;
  const journey = createJourney({ arrive: (to) => places.push(to), stayed: () => stayed++ });
  journey.go({
    to: "library",
    lead: 0,
    job: () => Promise.reject(new Error("offline")),
    failed: (error) => errors.push(error),
  });
  expect(await run(journey, DARKEN + LIGHTEN + 0.2)).toBe(0);
  expect(journey.at).toBe("room");
  expect(places).toEqual([]);
  expect(stayed).toBe(1);
  expect(errors).toHaveLength(1);
  expect(journey.go({ to: "hall", lead: 0 })).toBe(true);
  await run(journey, DARKEN + LIGHTEN + 0.2);
  expect(places).toEqual(["hall"]);
});
