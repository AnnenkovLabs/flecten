import { expect, test } from "bun:test";
import { Matrix4, Quaternion, Vector3 } from "three";
import type { Hand } from "../contracts";
import { createNewBook, lands } from "./new-book";

const TABLE = new Vector3(0, 0.9, -0.38);
const SLOT = new Vector3(-0.72, 1.45, -0.94);
const ORIGIN = new Vector3(0, 0, 0.1);

const hand = (): Hand => ({
  active: true,
  kind: "controller",
  grip: new Matrix4(),
  ray: new Matrix4(),
  tip: new Vector3(),
  previousTip: new Vector3(),
  squeeze: 0,
  grab: 0,
  primary: false,
  secondary: false,
  stick: { x: 0, y: 0 },
  stickDown: false,
  haptic() {},
});

function setup() {
  let landed = 0;
  const book = createNewBook({
    table: { position: TABLE, quaternion: new Quaternion() },
    slot: { position: SLOT, quaternion: new Quaternion() },
    origin: ORIGIN,
    landed: () => landed++,
  });
  const right = hand();
  const hands = [hand(), right] as const;
  /** The hand is at this place of the library. */
  const move = (point: Vector3): void => {
    right.tip.copy(point).add(ORIGIN);
    right.grip.setPosition(right.tip);
  };
  const run = (seconds: number): void => {
    for (let t = 0; t < seconds; t += 1 / 72) book.update(hands, 1 / 72);
  };
  const carry = (to: Vector3): void => {
    move(TABLE);
    run(0.05);
    right.grab = 1;
    run(0.05);
    expect(book.state).toBe("held");
    move(to);
    run(1);
    right.grab = 0;
  };
  return { book, right, hands, move, run, carry, landed: () => landed };
}

test("let go near the empty place, the book slides in once", () => {
  const { book, run, carry, landed } = setup();
  carry(SLOT.clone().add(new Vector3(0.15, -0.1, 0.1)));
  run(1);
  expect(book.state).toBe("shelved");
  expect(book.position.distanceTo(SLOT)).toBeLessThan(0.001);
  expect(landed()).toBe(1);
});

test("let go far from the shelves, it glides back to the table", () => {
  const { book, run, carry, landed } = setup();
  carry(new Vector3(0.4, 0.8, 0.1));
  run(1);
  expect(book.state).toBe("table");
  expect(book.position.distanceTo(TABLE)).toBeLessThan(0.001);
  expect(landed()).toBe(0);
});

test("a laser press from the chair takes it to the shelf by itself", () => {
  const { book, right, move, run, landed } = setup();
  move(new Vector3(0.2, 1, -0.05));
  book.press(right);
  run(0.4);
  expect(book.state).toBe("flying");
  run(0.5);
  expect(book.state).toBe("shelved");
  expect(landed()).toBe(1);
});

test("a press by a hand that is at the book leaves it to be carried", () => {
  const { book, right, move } = setup();
  move(TABLE);
  book.press(right);
  expect(book.state).toBe("table");
});

test("anywhere in front of the shelves counts, behind and beside do not", () => {
  expect(lands(new Vector3(0.5, 1.1, -0.6), SLOT)).toBe(true);
  expect(lands(new Vector3(0, 0.95, -0.4), SLOT)).toBe(false);
  expect(lands(new Vector3(0.9, 1.1, 0.1), SLOT)).toBe(false);
  expect(lands(new Vector3(0, 0.2, -0.9), SLOT)).toBe(false);
});
