import { afterEach, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { DictionaryRecord } from "../../shared/dictionary";
import { prefixHash } from "../../src/context/compactor";
import { estimateTokens } from "../../src/context/tokenizer";
import { PROFILE_4 } from "../../src/context/types";
import { collectGitSnapshot } from "../../src/core/git-context";
import { DeltaFrames } from "../../src/core/loop/delta-frames";
import type { LoopEvent } from "../../src/core/loop/types";
import { promptVersion } from "../../src/core/prompt";
import { startupRepoMap } from "../../src/core/repo-map";
import { matchDictionary } from "../../src/dictionary/match";

const dirs: string[] = [];

afterEach(async () => {
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

/** The BigInt FNV-1a 64 the split-halves implementation must reproduce digit for digit. */
function referenceHash(system: string, pageSummary: string): string {
  const input = system + String.fromCharCode(0) + pageSummary;
  let hash = 0xcbf29ce484222325n;
  for (let index = 0; index < input.length; index += 1) {
    hash ^= BigInt(input.charCodeAt(index));
    hash = (hash * 0x100000001b3n) & 0xffffffffffffffffn;
  }
  return hash.toString(16).padStart(16, "0");
}

describe("prefix hash", () => {
  test("matches the 64-bit reference for ASCII, Cyrillic, emoji and long inputs", () => {
    const samples: Array<[string, string]> = [
      ["", ""],
      ["a", ""],
      ["system prompt", "page summary"],
      ["Привет, мир", "итог страницы"],
      ["emoji 😀 and \uffff edge", ""],
      ["x".repeat(70_000), "y".repeat(9_000)],
    ];
    for (const [system, page] of samples) {
      expect(prefixHash(system, page)).toBe(referenceHash(system, page));
    }
  });
});

describe("token estimate", () => {
  test("keeps the estimates of the per-character implementation", () => {
    const samples: Array<[string, number]> = [
      ["Hello, world! This is plain prose with 12345 digits.", 14],
      ["Привет, мир! Это русский текст с числом 42.", 17],
      ['const x = { a: [1, 2, 3], b: "str" };\nfunction f(y) { return y?.z ?? 0; }', 24],
      ['{"name":"flecten","version":"0.2.2","list":[1,2,3],"nested":{"ok":true}}', 32],
      ["東京は日本の首都です。 emoji 😀👍🏽 mixed", 16],
      [
        "token eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9eyJzdWIiOiIxMjM0NTY3ODkwIn0abcDEF123+/== tail",
        54,
      ],
      ["line one\n\tindented line two\r\n   spaces   ", 12],
    ];
    for (const [text, tokens] of samples) {
      expect(estimateTokens(text, PROFILE_4).tokens).toBe(tokens);
    }
  });

  test("a remembered long text returns an equal, independent estimate", () => {
    const text = "const value = compute(input);\n".repeat(400);
    const first = estimateTokens(text, PROFILE_4);
    const second = estimateTokens(text, PROFILE_4);
    expect(second).toEqual(first);
    expect(second).not.toBe(first);
    const denser = estimateTokens(text, { ...PROFILE_4, charsPerToken: 3 });
    expect(denser.tokens).toBeGreaterThan(first.tokens);
    expect(estimateTokens(text, PROFILE_4)).toEqual(first);
  });
});

describe("delta frames", () => {
  function harness(frameMs: number) {
    const events: LoopEvent[] = [];
    let clock = 0;
    const frames = new DeltaFrames(
      (event) => events.push(event),
      frameMs,
      () => clock,
    );
    return {
      events,
      frames,
      advance(ms: number) {
        clock += ms;
      },
    };
  }

  test("sends the first delta at once and merges the rest of the frame", () => {
    const { events, frames } = harness(16);
    frames.push({ type: "message.delta", text: "a" });
    expect(events).toEqual([{ type: "message.delta", text: "a" }]);
    frames.push({ type: "message.delta", text: "b" });
    frames.push({ type: "message.delta", text: "c" });
    expect(events).toHaveLength(1);
    frames.flush();
    expect(events).toEqual([
      { type: "message.delta", text: "a" },
      { type: "message.delta", text: "bc" },
    ]);
  });

  test("any other event flushes pending text first, so order is preserved", () => {
    const { events, frames } = harness(16);
    frames.push({ type: "reasoning.delta", text: "think" });
    frames.push({ type: "reasoning.delta", text: "ing" });
    frames.push({ type: "message.started" });
    frames.push({ type: "message.delta", text: "answer" });
    frames.push({ type: "turn.started", turn: 2 });
    expect(events).toEqual([
      { type: "reasoning.delta", text: "think" },
      { type: "reasoning.delta", text: "ing" },
      { type: "message.started" },
      { type: "message.delta", text: "answer" },
      { type: "turn.started", turn: 2 },
    ]);
  });

  test("a delta after a quiet frame is not delayed", () => {
    const { events, frames, advance } = harness(16);
    frames.push({ type: "message.delta", text: "a" });
    advance(20);
    frames.push({ type: "message.delta", text: "b" });
    expect(events.map((event) => (event.type === "message.delta" ? event.text : ""))).toEqual([
      "a",
      "b",
    ]);
  });

  test("buffered text leaves on its own when the frame ends", async () => {
    const events: LoopEvent[] = [];
    const frames = new DeltaFrames((event) => events.push(event), 5);
    frames.push({ type: "message.delta", text: "a" });
    frames.push({ type: "message.delta", text: "b" });
    expect(events).toHaveLength(1);
    await Bun.sleep(30);
    expect(events).toEqual([
      { type: "message.delta", text: "a" },
      { type: "message.delta", text: "b" },
    ]);
  });
});

describe("repository map snapshot", () => {
  test("stays byte-identical when a file appears, then refreshes after it expires", async () => {
    const cwd = await mkdtemp(join(tmpdir(), "flecten-map-"));
    dirs.push(cwd);
    await mkdir(join(cwd, "src"));
    await writeFile(join(cwd, "src", "main.ts"), "export function start(): void {}\n");
    const started = Date.now();
    const first = await startupRepoMap(cwd, started);
    expect(first).toContain("src/main.ts: start");

    await writeFile(join(cwd, "src", "added.ts"), "export const added = 1;\n");
    expect(await startupRepoMap(cwd, started + 1_000)).toBe(first);

    // An expired snapshot is still served at once while the rebuild runs in the background.
    expect(await startupRepoMap(cwd, started + 11 * 60_000)).toBe(first);
    let refreshed = first;
    for (let attempt = 0; attempt < 100 && refreshed === first; attempt += 1) {
      await Bun.sleep(10);
      refreshed = await startupRepoMap(cwd, Date.now());
    }
    expect(refreshed).toContain("src/added.ts: added");
  });
});

describe("dictionary index reuse", () => {
  const entry = (definition: string): DictionaryRecord =>
    ({
      id: "kv-cache",
      term: "KV-cache",
      aliases: ["key value cache"],
      definition,
      source: "public",
    }) as DictionaryRecord;

  test("a reused index still returns the live entry", () => {
    const first = matchDictionary("how does the kv-cache work", [entry("old definition")]);
    expect(first.map((match) => match.entry.definition)).toEqual(["old definition"]);
    const second = matchDictionary("explain key value cache", [entry("new definition")]);
    expect(second.map((match) => match.entry.definition)).toEqual(["new definition"]);
    expect(second[0]?.matchedAlias).toBe("key value cache");
  });
});

describe("prompt version", () => {
  test("ignores whitespace-only edits and sees every other one", () => {
    const spaces = [9, 10, 11, 12, 13, 32, 0xa0, 0x2003, 0x2028, 0x3000, 0xfeff]
      .map((code) => String.fromCharCode(code))
      .join("");
    expect(promptVersion(`${spaces}alpha${spaces}beta gamma${spaces}`)).toBe(
      promptVersion("alpha beta gamma"),
    );
    expect(promptVersion("alpha beta gamma")).not.toBe(promptVersion("alpha betagamma"));
    expect(promptVersion(`alpha${String.fromCharCode(0x85)}beta`)).not.toBe(
      promptVersion("alpha beta"),
    );
  });
});

describe("git snapshot reuse", () => {
  test("reuse returns the last snapshot, a fresh read sees the new file", async () => {
    const cwd = await mkdtemp(join(tmpdir(), "flecten-git-"));
    dirs.push(cwd);
    const git = (...args: string[]) =>
      Bun.spawnSync({
        cmd: ["git", "-c", "user.name=t", "-c", "user.email=t@example.com", ...args],
        cwd,
        stdout: "ignore",
        stderr: "ignore",
      });
    git("init", "-q");
    await writeFile(join(cwd, "a.txt"), "a\n");
    git("add", "a.txt");
    git("commit", "-q", "-m", "init");
    const first = await collectGitSnapshot(cwd);
    expect(first?.totalDirty).toBe(0);

    await writeFile(join(cwd, "b.txt"), "b\n");
    expect(await collectGitSnapshot(cwd, true)).toBe(first);
    expect((await collectGitSnapshot(cwd))?.totalDirty).toBe(1);
  });
});
