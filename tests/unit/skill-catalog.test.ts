import { expect, test } from "bun:test";
import { fitSkillCatalog, renderSkillCatalog } from "../../src/skills/catalog";
import type { Skill } from "../../src/skills/schema";

const skill = (name: string, description: string, extra: Partial<Skill> = {}): Skill => ({
  name,
  description,
  location: `/tmp/${name}/SKILL.md`,
  directory: `/tmp/${name}`,
  source: "project",
  trust: "trusted",
  ...extra,
});

test("names every trusted skill and shortens only the longest descriptions", () => {
  const long = Array.from({ length: 60 }, (_, index) => skill(`long-${index}`, "x".repeat(2000)));
  const catalog = renderSkillCatalog([
    ...long,
    skill("short", "Deploy the service.", { allowedTools: ["bash"] }),
    skill("blocked", "Never offered.", { trust: "untrusted" }),
  ]);
  for (const { name } of long) expect(catalog).toContain(`\`${name}\``);
  expect(catalog).toContain("- `short`: Deploy the service. (limits tools to `bash`)");
  expect(catalog).not.toContain("blocked");
  expect(catalog?.length).toBeLessThan(28_000);
});

test("shows when to use a skill in place of its description, and every name in any space", () => {
  const skills = Array.from({ length: 300 }, (_, index) => skill(`s${index}`, "x".repeat(900)));
  const moments = new Map([["s7", "Use when releasing."]]);
  expect(renderSkillCatalog(skills.slice(7, 8), moments)).toContain("- `s7`: Use when releasing.");
  expect(renderSkillCatalog(skills.slice(7, 8), moments)).not.toContain("xxx");
  for (const chars of [0, 12_000, 20_000]) {
    const catalog = fitSkillCatalog(skills, moments, chars);
    for (const { name } of skills) expect(catalog).toContain(`- \`${name}\``);
    if (chars > 0) expect(catalog.length).toBeLessThanOrEqual(chars);
  }
});
