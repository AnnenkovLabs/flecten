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
