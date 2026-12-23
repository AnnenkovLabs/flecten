import { describe, expect, test } from "bun:test";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  type DaemonRecord,
  daemonRecordPath,
  formatCursor,
  parseCursor,
  parseDaemonRecord,
  readDaemonRecord,
} from "../../shared/daemon-protocol.cjs";
import { commandIssue, commandTimeout, isWireCommand } from "../../src/daemon/command-check";
import { EventRing, type RingLimits } from "../../src/daemon/event-ring";
import { SANDBOX_WAIT_MS } from "../../src/sandbox/setup";

const record: DaemonRecord = {
  name: "flectend",
  pid: 4242,
  url: "http://127.0.0.1:51234",
  token: "a".repeat(64),
  protocolVersion: 1,
  version: "0.2.6",
  epoch: "0123456789abcdef",
  startedAt: "2026-12-13T10:00:00.000Z",
  owned: true,
};

describe("cursor and discovery record", () => {
  test("a cursor round-trips and anything else is not a cursor", () => {
    expect(formatCursor("abc", 7)).toBe("abc-7");
    expect(parseCursor("abc-7")).toEqual({ epoch: "abc", cursor: 7 });
    expect(parseCursor("a-b-12")).toEqual({ epoch: "a-b", cursor: 12 });
    const invalid = ["", "7", "-7", "abc-", "abc-1.5", "abc-1e3", `abc-${"9".repeat(17)}`];
    for (const value of [...invalid, "x".repeat(200)]) expect(parseCursor(value)).toBeNull();
  });

  test("the record is trusted only when it points at this machine", () => {
    expect(parseDaemonRecord(JSON.stringify(record))).toEqual(record);
    const broken = [
      { url: "http://192.168.1.10:51234" },
      { url: "http://example.com:51234" },
      { url: "http://localhost:51234" },
      { url: "https://127.0.0.1:51234" },
      { url: "http://127.0.0.1" },
      { url: "http://user:pass@127.0.0.1:51234" },
      { url: "http://127.0.0.1:51234/path" },
      { url: "http://127.0.0.1:51234/?next=1" },
      { url: 51234 },
      { name: "other" },
      { pid: 0 },
      { pid: "4242" },
      { protocolVersion: 0 },
      { token: "short" },
      { epoch: "" },
      { version: 3 },
    ];
    for (const change of broken) {
      expect(parseDaemonRecord(JSON.stringify({ ...record, ...change }))).toBeNull();
    }
    for (const text of ["", "null", "[]", "{", '"flectend"']) {
      expect(parseDaemonRecord(text)).toBeNull();
    }
  });

  test("reads the record of a profile, or nothing", () => {
    const profile = mkdtempSync(join(tmpdir(), "flecten-record-"));
    try {
      expect(readDaemonRecord(profile)).toBeNull();
      writeFileSync(daemonRecordPath(profile), JSON.stringify(record));
      expect(readDaemonRecord(profile)).toEqual(record);
      writeFileSync(daemonRecordPath(profile), "not json");
      expect(readDaemonRecord(profile)).toBeNull();
    } finally {
      rmSync(profile, { recursive: true, force: true });
    }
  });
});

describe("command envelope", () => {
  test("needs an object, a known type and a string request id", () => {
    expect(commandIssue({ type: "status" })).toBeNull();
    expect(isWireCommand({ type: "run", requestId: "r1", text: "hi" })).toBe(true);
    expect(commandIssue("status")).toEqual({ message: "command must be an object" });
    expect(commandIssue({ type: "status", requestId: 1 })).toEqual({
      message: "requestId must be a string",
    });
    expect(commandIssue({ requestId: "r1" })).toEqual({
      message: "command type is required",
      requestId: "r1",
    });
    // A name that exists on every object is still not a command.
    expect(commandIssue({ type: "toString" })).toEqual({ message: "unknown command: toString" });
    expect(commandIssue({ type: "nope", requestId: "r2" })).toEqual({
      message: "unknown command: nope",
      requestId: "r2",
    });
  });
});

test("a command that waits for a sandbox, a push or a checkout gets the time for it", () => {
  const minutes = (type: string) => commandTimeout(type, 60_000) / 60_000;
  // 3 min of checkout and 30 of setup happen inside the innermost limit.
  expect(SANDBOX_WAIT_MS).toBeGreaterThan(33 * 60_000);
  for (const type of ["chat.move.land", "chat.move.landed", "sandboxes.create"])
    expect(commandTimeout(type, 60_000)).toBe(SANDBOX_WAIT_MS + 60_000);
  expect([minutes("chat.move.pack"), minutes("git.run"), minutes("pulls.checkout")]).toEqual([
    11, 19, 44,
  ]);
  expect(minutes("status")).toBe(1);
});

describe("replay ring", () => {
  function ring(limits: RingLimits = { maxEntries: 3, maxChars: 1_000 }, floor = 0): EventRing {
    let cursor = floor;
    const next = (): number => {
      cursor += 1;
      return cursor;
    };
    return new EventRing(next, floor, limits);
  }
  const lines = (events: EventRing, after: number, clientId?: string) =>
    events.after(after, clientId)?.map((entry) => entry.line) ?? null;

  test("returns everything after a cursor it still covers", () => {
    const events = ring();
    expect(events.head).toBe(0);
    expect(lines(events, 0)).toEqual([]);
    events.append("a");
    events.append("b");
    expect(events.head).toBe(2);
    expect(lines(events, 0)).toEqual(["a", "b"]);
    expect(lines(events, 1)).toEqual(["b"]);
    expect(lines(events, 2)).toEqual([]);
  });

  test("refuses a cursor it no longer covers instead of replaying with a hole", () => {
    const events = ring();
    for (const line of ["a", "b", "c", "d", "e"]) events.append(line);
    expect(lines(events, 1)).toBeNull();
    expect(lines(events, 2)).toEqual(["c", "d", "e"]);
    expect(lines(events, 6)).toBeNull();
  });

  test("evicts by size as well as by count", () => {
    const events = ring({ maxEntries: 100, maxChars: 10 });
    for (const line of ["12345", "67890", "abc"]) events.append(line);
    expect(lines(events, 0)).toBeNull();
    expect(lines(events, 1)).toEqual(["67890", "abc"]);
  });

  test("shows a reply only to the client it belongs to", () => {
    const events = ring();
    events.append("event");
    events.append("reply", "client-a");
    expect(lines(events, 0, "client-a")).toEqual(["event", "reply"]);
    expect(lines(events, 0, "client-b")).toEqual(["event"]);
    expect(lines(events, 0)).toEqual(["event"]);
  });

  test("starts above the cursors issued before it existed", () => {
    const events = ring(undefined, 40);
    expect(events.head).toBe(40);
    expect(lines(events, 39)).toBeNull();
    expect(lines(events, 40)).toEqual([]);
    expect(events.append("first").cursor).toBe(41);
  });
});
