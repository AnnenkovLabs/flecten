import { expect, test } from "bun:test";
import { createDuty, type Phase } from "./duty";

function run() {
  const log: string[] = [];
  const duty = createDuty((kind, first) => {
    log.push(first ? `${kind} first` : kind);
    duty.played();
  });
  const pass = (seconds: number, phase: Phase = "working", free = true) => {
    for (let i = 0; i < seconds * 10; i++) duty.update(0.1, phase, free);
  };
  return { log, duty, pass };
}

test("short work brings no round", () => {
  const { log, pass } = run();
  pass(5);
  pass(1, "idle");
  pass(5);
  expect(log).toEqual([]);
});

test("rounds follow each other for as long as the agent works, with a rest between them", () => {
  const { log, pass } = run();
  pass(7);
  expect(log).toEqual(["blades first"]);
  pass(20);
  expect(log).toHaveLength(1);
  pass(60);
  expect(log).toEqual(["blades first", "toss", "squats", "blades"]);
});

test("words between two steps of the work do not cut the rest short", () => {
  const { log, pass } = run();
  pass(7);
  pass(3, "talking");
  pass(20);
  expect(log).toHaveLength(1);
});

test("it waits while a card or the keyboard needs the person", () => {
  const { log, pass } = run();
  pass(40, "working", false);
  expect(log).toEqual([]);
  pass(7);
  expect(log).toEqual(["blades first"]);
});
