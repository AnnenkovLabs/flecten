import { describe, expect, test } from "bun:test";
import { indexOfKey, itemKey, lineStart, readableAt, saysAfter } from "../../ui/src/lib/new-line";
import { rowEntries } from "../../ui/src/lib/thread-selection";
import type { ThreadItem } from "../../ui/src/lib/types";

const own = (id: string, variant = id): ThreadItem => ({
  kind: "message",
  id,
  text: id,
  versions: { messageId: variant, variantId: variant, variants: [variant], index: 0, count: 1 },
});
const answer = (id: string, extra: Partial<Extract<ThreadItem, { kind: "answer" }>> = {}) =>
  ({ kind: "answer", id, text: id, ...extra }) as ThreadItem;
const run = (id: string) => ({ kind: "run", id }) as unknown as ThreadItem;
const notice = (id: string) => ({ kind: "notice", id }) as unknown as ThreadItem;
const say = (id: string) =>
  answer(id, { lineCard: { kind: "say", id, text: id, result: {} as never } });

const chat = [own("m1"), run("r1"), answer("a1"), own("m2"), run("r2"), answer("a2"), answer("a3")];
const key = (items: ThreadItem[], index: number) => itemKey(items, index) as string;

describe("the New line", () => {
  test("positions survive replay, which recreates row ids", () => {
    const replayed = chat.map((item) => ({ ...item, id: `${item.id}-again` }) as ThreadItem);
    expect(indexOfKey(replayed, key(chat, 5))).toBe(5);
    expect(key(chat, 6)).toBe("m2/answer:1");
    expect(itemKey(chat, 1)).toBeUndefined();
  });

  test("stands above the activity of the first unread answer", () => {
    const items = [...chat, own("m3"), run("r3"), answer("a4")];
    expect(lineStart(items, key(items, 6))).toBe(8);
    expect(lineStart(items, key(items, 9))).toBeUndefined();
    const later = [...items, notice("n"), run("r4"), answer("a5")];
    expect(lineStart(later, key(items, 9))).toBe(10);
    expect(lineStart(chat, key(chat, 2))).toBe(4);
  });

  test("never for one's own message, activity alone, another branch or a first opening", () => {
    expect(lineStart([...chat, own("m3")], key(chat, 2))).toBeUndefined();
    expect(lineStart([...chat, run("r"), notice("n")], key(chat, 6))).toBeUndefined();
    expect(lineStart(chat, "gone/answer:0")).toBeUndefined();
    expect(lineStart(chat, null)).toBeUndefined();
    // Nothing read yet, but the only unread thing is the very first row.
    expect(lineStart([say("s")], "")).toBeUndefined();
  });

  test("a reply reads everything before it, even unseen", () => {
    expect(lineStart([...chat, own("m3"), answer("a4")], key(chat, 2))).toBe(8);
  });

  test("a message without a durable id yet is never saved", () => {
    const pending = { kind: "message", id: "p", text: "p" } as ThreadItem;
    expect(itemKey([pending, answer("a")], 1)).toBeUndefined();
    expect(readableAt([own("m"), answer("a"), answer("b", { streaming: true })], 2)?.index).toBe(1);
  });

  test("a line counts only what the server says is unread on any device", () => {
    const items = [own("m1"), say("s1"), say("s2"), say("s3")];
    expect(lineStart(items, "card:s1", 3)).toBe(2);
    expect(lineStart(items, "card:s1", 1)).toBe(3);
    // Read on the phone.
    expect(lineStart(items, "card:s1", 0)).toBeUndefined();
    // Never opened here: the count alone decides.
    expect(lineStart(items, null, 2)).toBe(2);
    expect(saysAfter(items, 1)).toBe(2);
  });
});

test("the rows holding a selection stay mounted beside the window, in order", () => {
  const ids = Array.from({ length: 10 }, (_, index) => `i${index}`);
  const entries = rowEntries(ids, { start: 4, end: 6 }, [8, 1, 5], (index) => index * 10);
  expect(entries.map((entry) => ("index" in entry ? entry.index : -entry.height))).toEqual([
    -10, 1, -20, 4, 5, -20, 8, -10,
  ]);
});
