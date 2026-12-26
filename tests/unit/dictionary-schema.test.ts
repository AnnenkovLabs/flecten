import { describe, expect, test } from "bun:test";
import {
  DictionaryCategorySchema,
  DictionaryIndexSchema,
  type DictionaryRecord,
} from "../../shared/dictionary";

function entry(id: string, term: string, aliases: string[] = []): DictionaryRecord {
  return {
    id,
    term,
    aliases,
    category: "test",
    definition: `${term} definition`,
    sources: [],
    source: "public",
  };
}

describe("dictionary resolution", () => {
  test("validates categories and rejects manifest paths outside the data folder", () => {
    expect(
      DictionaryIndexSchema.safeParse({ schemaVersion: 1, categories: ["../secrets.json"] })
        .success,
    ).toBe(false);
    expect(
      DictionaryIndexSchema.safeParse({ schemaVersion: 1, categories: [".json"] }).success,
    ).toBe(false);
    expect(
      DictionaryCategorySchema.safeParse({
        schemaVersion: 1,
        category: "other",
        entries: [entry("first", "Term")],
      }).success,
    ).toBe(false);
    const { source: _, ...valid } = entry("first", "Term");
    expect(
      DictionaryCategorySchema.safeParse({
        schemaVersion: 1,
        category: "test",
        entries: [valid, valid],
      }).success,
    ).toBe(false);
  });
});
