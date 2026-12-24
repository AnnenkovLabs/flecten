import { expect, test } from "bun:test";
import { createOffer } from "./offer";

function run() {
  const log: string[] = [];
  const offer = createOffer(
    (on) => log.push(on ? `show ${offer.kind}` : "hide"),
    () => log.push("say"),
  );
  const pass = (seconds: number, working = true, free = true) => {
    for (let i = 0; i < seconds * 10; i++) offer.update(0.1, working, free);
  };
  return { log, offer, pass };
}

test("short work brings no offer", () => {
  const { log, pass } = run();
  pass(19);
  pass(1, false);
  pass(19);
  expect(log).toEqual([]);
});

test("one offer per piece of work, another round each time, spoken once", () => {
  const { log, pass } = run();
  pass(60);
  pass(1, false);
  pass(25);
  expect(log).toEqual(["show blades", "say", "hide", "show toss"]);
});

test("it steps aside for a card and is gone after a round", () => {
  const { log, offer, pass } = run();
  pass(21);
  pass(2, true, false);
  pass(1);
  offer.played();
  pass(60);
  expect(log).toEqual(["show blades", "say", "hide", "show blades", "hide"]);
});
