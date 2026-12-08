import { describe, expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import type { DictionaryRecord } from "../../shared/dictionary";
import { estimateTokens } from "../../src/context/tokenizer";
import { PROFILE_4 } from "../../src/context/types";
import { matchDictionary } from "../../src/dictionary/match";
import { nativeAddon } from "../../src/native";
import { findBm25LinesInFile } from "../../src/tools/grep/bm25";
import { diffText } from "../../src/tools/util/diff";

function withNativeDisabled<T>(fn: () => T): T {
  const previous = process.env.FLECTEN_DISABLE_NATIVE;
  process.env.FLECTEN_DISABLE_NATIVE = "1";
  try {
    return fn();
  } finally {
    if (previous === undefined) delete process.env.FLECTEN_DISABLE_NATIVE;
    else process.env.FLECTEN_DISABLE_NATIVE = previous;
  }
}

describe("native Rust addon parity with TypeScript fallback", () => {
  test("native addon loads when built and matches TypeScript on estimateTokens", () => {
    const builtAddonPath = resolve(import.meta.dir, "../../dist/flecten-native.node");
    if (existsSync(builtAddonPath)) {
      expect(nativeAddon()).not.toBeNull();
    }
    const samples = [
      "",
      "short",
      "Hello, world! This is plain prose with 12345 digits.",
      "Привет, мир! Это русский текст с числом 42.",
      'const x = { a: [1, 2, 3], b: "str" };\nfunction f(y) { return y?.z ?? 0; }',
      '{"name":"flecten","version":"0.2.2","list":[1,2,3],"nested":{"ok":true}}',
      "東京は日本の首都です。 emoji 😀👍🏽 mixed",
      "token eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9eyJzdWIiOiIxMjM0NTY3ODkwIn0abcDEF123+/== tail",
      "line one\n\tindented line two\r\n   spaces   ",
      "const value = compute(input);\n".repeat(400),
    ];
    for (const profile of [PROFILE_4, { ...PROFILE_4, charsPerToken: 3 }]) {
      for (const text of samples) {
        const rust = estimateTokens(text, profile);
        const js = withNativeDisabled(() => estimateTokens(text, profile));
        expect(rust).toEqual(js);
      }
    }
  });

  test("persistent NativeDictionaryIndex matches TypeScript across overrides, layouts and typos", () => {
    const entries: DictionaryRecord[] = [
      {
        id: "kv-cache",
        term: "KV-cache",
        aliases: ["key value cache", "кэш ключей"],
        definition: "public def",
        source: "public",
      } as DictionaryRecord,
      {
        id: "kv-cache",
        term: "KV-cache",
        aliases: ["key value cache"],
        definition: "local override def",
        source: "local",
      } as DictionaryRecord,
      {
        id: "compaction",
        term: "Compaction",
        aliases: ["context compaction", "компактизация"],
        definition: "compaction def",
        source: "public",
      } as DictionaryRecord,
    ];
    const prompts = [
      "how does kv-cache work?",
      "explain key value cache and context compactoin",
      "что такое rjvgfrnbpfwbz в промпте?",
      "",
    ];
    for (const prompt of prompts) {
      const rust = matchDictionary(prompt, entries);
      const js = withNativeDisabled(() => matchDictionary(prompt, entries));
      expect(rust).toEqual(js);
    }
    // Live entry objects stay fresh when a new array carries an updated definition.
    const updated = entries.map((e) =>
      e.id === "compaction" ? { ...e, definition: "updated def" } : e,
    );
    const matches = matchDictionary("explain compaction", updated);
    expect(matches[0]?.entry.definition).toBe("updated def");
  });

  test("native BM25 and diffText match TypeScript fallback exactly", () => {
    const lines = [
      "import { something } from './other';",
      "export function refreshExtensions(explicit: boolean) {",
      "  const promptStability = new PromptStability();",
      "  return promptStability;",
      "}",
      "// unrelated comment line",
      "const count = 42;",
    ];
    const terms = ["refresh", "extensions", "prompt", "stability"];
    expect(findBm25LinesInFile(lines, terms, "src/app/service.ts")).toEqual(
      withNativeDisabled(() => findBm25LinesInFile(lines, terms, "src/app/service.ts")),
    );

    const before = lines.join("\r\n");
    const after = lines
      .join("\n")
      .replace("refreshExtensions", "refreshAllExtensions")
      .replace("count = 42", "count = 99");
    expect(diffText(before, after)).toEqual(withNativeDisabled(() => diffText(before, after)));
    expect(diffText("", after)).toEqual(withNativeDisabled(() => diffText("", after)));
    expect(diffText(before, "")).toEqual(withNativeDisabled(() => diffText(before, "")));
    expect(diffText(after, after)).toEqual(withNativeDisabled(() => diffText(after, after)));
  });
});
