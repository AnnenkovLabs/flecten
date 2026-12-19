import { expect, test } from "bun:test";
import { renderSkillCatalog } from "../../src/skills/catalog";
import type { Skill } from "../../src/skills/schema";

test("names every trusted skill and shortens only the longest descriptions", () => {
  const skill = (name: string, description: string, extra: Partial<Skill> = {}): Skill => ({
    name,
    description,
    location: `/tmp/${name}/SKILL.md`,
    directory: `/tmp/${name}`,
    source: "project",
    trust: "trusted",
    ...extra,
  });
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
