import { expect, test } from "bun:test";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import popular from "../../crates/mcp-host/src/setup/popular.json";
import { PERMISSION_WORDS, permissionText } from "../../ui/src/lib/browser-library/permissions";
import { BUILTIN_COMMANDS } from "../../ui/src/lib/composer/commands";
import { english } from "../../ui/src/lib/i18n/catalogs";
import { setLocale } from "../../ui/src/lib/i18n.svelte";
import { riskLine } from "../../ui/src/lib/lines/risks";
import { serverLogo } from "../../ui/src/lib/mcp/logo";
import { MCP_LOGOS } from "../../ui/src/lib/mcp/logos.generated";
import { POPULAR_TEXTS } from "../../ui/src/lib/mcp/popular";
import { SKILL_SOURCE_OPTIONS } from "../../ui/src/lib/settings/skill-sources";

// The window has its own command, word or logo for every name in these lists of the core.
const REPO = resolve(import.meta.dir, "../..");
const read = (path: string) => readFileSync(resolve(REPO, path), "utf8");

/** What `entry` finds between `start` and the end of that list in a source of the core. */
function listed(path: string, start: string, end: string, entry: RegExp): string[] {
  const [, after] = read(path).split(start);
  if (after === undefined) throw new Error(`${path} has no "${start}"`);
  const found = [...(after.split(end)[0] ?? "").matchAll(entry)].flatMap(([, name]) => name ?? []);
  expect(found).not.toEqual([]);
  return found;
}

test("the composer has the commands that an agent can name", () => {
  const source = "crates/agent-tools/src/product/other.rs";
  const names = listed(source, "BUILTIN_SLASH: ", "\n];", /^ {4}\("([^"]+)"/gm);
  expect(BUILTIN_COMMANDS.map((command) => command.name as string)).toEqual(names);
});

test("the settings offer every place skills are read from", () => {
  const source = "crates/config/src/schema/features.rs";
  const ids = listed(source, "str_enum!(SkillSourceId {", "});", /= "([^"]+)"/g);
  expect(SKILL_SOURCE_OPTIONS.map((option) => option.id as string)).toEqual(ids);
});

test("every destructive rule has words for the person", () => {
  const source = "crates/policy/src/destructive/rules.rs";
  const labels = listed(source, "DEFAULT_DESTRUCTIVE_RULES", "\n});", /"([A-Z][^"]+)"\)/g);
  setLocale("ru");
  for (const label of labels) expect(riskLine([{ id: "rule", label }])).not.toBe(label);
});

test("every text of a line template can be shown in the interface language", () => {
  for (const id of ["github", "business", "personal"]) {
    const [, fields, role] = read(`prompts/lines/templates/${id}.md`).split("---\n");
    const { name, watches } = Bun.YAML.parse(fields ?? "") as {
      name: string;
      watches: { title: string }[];
    };
    for (const text of [name, role?.trim(), ...watches.map((watch) => watch.title)])
      expect(english).toHaveProperty([text ?? ""]);
  }
});

test("every popular server has a logo, and every logo has its file", () => {
  const without = popular.filter(
    ({ id, server }) => !serverLogo({ id, address: ("url" in server && server.url) || "" }),
  );
  expect(without.map((draft) => draft.id)).toEqual([]);
  for (const file of MCP_LOGOS.values())
    expect(existsSync(resolve(REPO, "ui/public", file))).toBe(true);
});

test("every text of the popular servers has a translation key", () => {
  const written = popular.map(({ id, description, fields }) => {
    const texts = fields?.map((field) => [
      field.key,
      { label: field.label, ...("description" in field ? { description: field.description } : {}) },
    ]);
    return [id, { description, ...(texts ? { fields: Object.fromEntries(texts) } : {}) }];
  });
  expect(POPULAR_TEXTS as unknown).toEqual(Object.fromEntries(written));
});

test("the window words every extension permission that the core words", () => {
  setLocale("en");
  const source = "crates/browser-extensions/src/permissions.rs";
  const worded = listed(source, "const WORDS: ", "\n];", /\(\s*"([^"]+)",\s*"[^"]+",?\s*\)/g);
  expect(Object.keys(PERMISSION_WORDS).sort()).toEqual(worded.sort());
  expect(permissionText({ id: "sites" })).toBe("Read and change data on all websites");
  expect(permissionText({ id: "sites", sites: ["a.test", "b.test"], more: 3 })).toBe(
    "Read and change data on a.test, b.test and 3 more",
  );
  expect(permissionText({ id: "constructor" })).toBe('Use "constructor"');
});
