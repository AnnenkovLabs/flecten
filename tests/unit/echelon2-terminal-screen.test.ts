import { describe, expect, test } from "bun:test";
import {
  detectWaitingForInput,
  isWaitingForTerminalInput,
  parseProcStatTpgid,
} from "../../src/terminal/input-wait";
import { Vt100Screen } from "../../src/terminal/vt100";

const screen = (text: string, cols = 40, rows = 5, scrollback = 100): string => {
  const vt = new Vt100Screen(cols, rows, scrollback);
  vt.write(text);
  return vt.render();
};

describe("vt100 screen", () => {
  test("carriage-return progress bars collapse to their final state", () => {
    expect(screen("progress 10%\rprogress 50%\rprogress 100%\ndone\n")).toBe("progress 100%\ndone");
  });
  test("keeps lines that scroll off the top", () => {
    expect(screen("1\n2\n3\n4\n5\n6\n7", 10, 3)).toBe("1\n2\n3\n4\n5\n6\n7");
  });
  test("joins rows wrapped at the right margin", () => {
    expect(screen("abcdefgh\nx", 5, 4)).toBe("abcdefgh\nx");
  });
  test("applies erase and cursor moves", () => {
    expect(screen("abc\rX\u001b[K")).toBe("X");
    expect(screen("\u001b[2;3HX")).toBe("\n  X");
    expect(screen("old\u001b[2J\u001b[Hnew")).toBe("new");
  });
  test("full-screen apps on the alternate screen leave no history", () => {
    expect(screen("main\n\u001b[?1049hTUI frame\u001b[?1049l")).toBe("main");
  });
  test("scrollback stays bounded", () => {
    const vt = new Vt100Screen(10, 2, 3);
    vt.write("a\nb\nc\nd\ne\nf");
    expect(vt.render()).toBe("b\nc\nd\ne\nf");
  });
});

describe("input wait probe", () => {
  test("parses the foreground process group from /proc stat", () => {
    expect(parseProcStatTpgid("123 (my (odd) shell) S 1 123 123 34816 456 4194560")).toEqual({
      pgrp: 123,
      tpgid: 456,
    });
    expect(parseProcStatTpgid("garbage")).toBeUndefined();
  });
  test("invalid or missing pids report running", async () => {
    expect(await isWaitingForTerminalInput(-1)).toBe(false);
    expect(await isWaitingForTerminalInput(999_999_999)).toBe(false);
    expect(await detectWaitingForInput(undefined)).toEqual({ waiting: false });
  });
});
