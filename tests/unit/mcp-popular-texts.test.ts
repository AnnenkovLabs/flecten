import { expect, test } from "bun:test";
import popular from "../../src/mcp/setup/popular.json";
import { POPULAR_TEXTS } from "../../ui/src/lib/mcp/popular";

test("every text of the popular servers has a translation key", () => {
  const written = popular.map((entry) => {
    const fields = entry.fields?.map((field) => [
      field.key,
      { label: field.label, ...("description" in field ? { description: field.description } : {}) },
    ]);
    const texts = { description: entry.description };
    return [entry.id, fields ? { ...texts, fields: Object.fromEntries(fields) } : texts];
  });
  expect(POPULAR_TEXTS as unknown).toEqual(Object.fromEntries(written));
});
