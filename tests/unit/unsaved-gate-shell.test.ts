import { expect, test } from "bun:test";
import { createRequire } from "node:module";

const { unsavedGate } = createRequire(import.meta.url)("../../shell/unsaved.mjs");

test("a window with unsaved files opens only chats of its own folder", () => {
  let report = (_event: unknown, _value: boolean): void => {};
  const events: unknown[] = [];
  const gate = unsavedGate({
    ipcMain: {
      on: (_channel: string, listener: typeof report) => {
        report = listener;
      },
    },
    isTrusted: () => true,
    blocked: () => events.push({ type: "project.blocked" }),
    openChat: (id: string) => events.push({ type: "session.open", id }),
    sameFolder: (_location: string | null, path: string | null) => path === "/here",
  });
  let gone = false;
  expect(gate.stays(null, "/there")).toBe(false);
  report({ sender: { isDestroyed: () => gone } }, true);
  expect([gate.stays(null, "/there"), gate.stays(null, "/here", "chat")]).toEqual([true, true]);
  expect(events).toEqual([{ type: "project.blocked" }, { type: "session.open", id: "chat" }]);
  gone = true;
  expect(gate.holds()).toBe(false);
});
