import { describe, expect, test } from "bun:test";
import { readdir } from "node:fs/promises";
import { DictionaryCategorySchema, DictionaryIndexSchema } from "../../shared/dictionary";
import { PublicDictionary } from "../../src/dictionary/public";

// Ids of the entries imported from the mera-os-public terms archive, see docs/DICTIONARY.md.
const ARCHIVE_PREFIX = "mera-";
const root = new URL("../../src/dictionary/data/", import.meta.url);
const index = DictionaryIndexSchema.parse(await Bun.file(new URL("index.json", root)).json());
const categories = await Promise.all(
  index.categories.map(async (filename) =>
    DictionaryCategorySchema.parse(await Bun.file(new URL(filename, root)).json()),
  ),
);
const published = categories.flatMap((category) => category.entries);
const byName = (left: string, right: string) => left.localeCompare(right);
const byId = (left: { id: string }, right: { id: string }) => left.id.localeCompare(right.id);

describe("published dictionary", () => {
  test("the index lists every category file in the data folder and nothing else", async () => {
    const names = await readdir(root);
    const files = names.filter((name) => name.endsWith(".json") && name !== "index.json");
    expect([...index.categories].sort(byName)).toEqual(files.sort(byName));
  });

  test("every category file is named after its category and has entries", () => {
    expect(categories.map((category) => `${category.category}.json`)).toEqual(index.categories);
    expect(categories.filter((category) => category.entries.length === 0)).toEqual([]);
  });

  test("entry ids are unique across categories", () => {
    expect(new Set(published.map((entry) => entry.id)).size).toBe(published.length);
  });

  test("every published entry is bundled for offline use and nothing else is", () => {
    const bundled = new PublicDictionary("/unused").snapshot().entries;
    expect(bundled.filter((entry) => entry.source !== "public")).toEqual([]);
    const offline = bundled.map(({ source: _source, ...entry }) => entry).sort(byId);
    expect(offline).toEqual([...published].sort(byId));
  });

  test("archive imports are bundled with their original sources and clarifications", () => {
    const imported = published.filter((entry) => entry.id.startsWith(ARCHIVE_PREFIX));
    const unsourced = imported.filter((entry) => entry.sources.length === 0);
    const unclarified = imported.filter((entry) => entry.clarification === undefined);
    expect(imported.length).toBeGreaterThan(0);
    expect(unsourced.map((entry) => entry.id)).toEqual([]);
    expect(unclarified.map((entry) => entry.id)).toEqual([]);
  });
});
