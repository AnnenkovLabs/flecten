import { describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, realpath, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { workerTool } from "../../src/app/worker-tool";
import type { InstructionLocations } from "../../src/context";
import { promptBudget } from "../../src/context";
import { buildPrompt, buildSystemPrompt, promptStamp, promptVersion } from "../../src/core/prompt";

function locations(overrides: Partial<InstructionLocations> = {}): InstructionLocations {
  return {
    managed: [],
    user: [],
    project: [],
    local: [],
    nested: false,
    ...overrides,
  };
}

async function tempProject(): Promise<string> {
  return realpath(await mkdtemp(join(tmpdir(), "flecten-prompt-")));
}

describe("summary presentation", () => {
  test.each([{}, { role: "talker" as const }])(
    "prefers HTML and the built-in kit for user-facing summaries: %j",
    async (options) => {
      const built = await buildPrompt(process.cwd(), { ...options, instructions: locations() });
      expect(built.system).toContain("Use one trailing HTML block for final task summaries");
      expect(built.system).toContain("Prefer the built-in kit for everyday results");
      expect(built.system).toContain(
        "Clarifying questions and ordinary conversation use Markdown outside HTML blocks",
      );
      expect(built.system).toContain("a one-fact result needs only an HTML paragraph");
      expect(built.system).toContain("Respect an explicitly requested output format");
      expect(built.budget.parts.find((part) => part.id === "response-format")).toMatchObject({
        trimmed: false,
        omitted: false,
      });
      if (options.role === "talker") {
        expect(built.system).toContain(
          "add headings when they separate meaningful parts of the result",
        );
        expect(built.system).toContain("Do not use Markdown headings unless presenting");
        expect(built.system).toContain("Focus the brief on taste and the real end result");
        expect(built.system).toContain("Do not turn briefs or steers into verification checklists");
        expect(built.system).not.toContain("and how to verify the result");
        expect(built.system).not.toContain("Match verification to the outcome");
      }
    },
  );

  test("Talker can request parallel subagents within one Worker assignment", async () => {
    const { name, description, parameters } = workerTool(async () => ({}));
    const { system } = await buildPrompt(process.cwd(), {
      role: "talker",
      instructions: locations(),
      tools: [{ name, description, parameters }],
    });
    expect(system).toContain("Count the Worker's capabilities as your own");
    expect(system).toContain("multiple subagents in parallel through its built-in `task` tool");
    expect(system).toContain("Preserve the requested count, roles, parallelism and constraints");
    expect(system).toContain("ask only what they should work on");
    expect(system).toContain(
      "Never substitute a sequential plan or claim a launch before confirmation",
    );
    expect(description).toContain("one Worker assignment");
    expect(description).toContain("multiple subagents in parallel");
    expect(description).not.toContain("Only one task can run at a time");
  });

  test("worker tool schema focuses Talker briefs on taste and end results rather than check checklists", () => {
    const tool = workerTool(async () => ({}));
    const properties = tool.parameters.properties as Record<string, { description?: string }>;
    expect(tool.description).toContain("desired output and taste");
    expect(tool.description).toContain("rather than verification checklists");
    expect(properties.task?.description).toContain("taste, user intent, and the real end result");
    expect(properties.task?.description).toContain("Omit verification checklists");
    expect(properties.assignment?.description).toContain("real result and user taste");
    expect(properties.message?.description).toContain("updated intent, taste, or output changes");
  });

  test.each([{ role: "worker" as const }, { responseFormat: "structured" as const }])(
    "keeps internal result contracts separate: %j",
    async (options) => {
      const built = await buildPrompt(process.cwd(), { ...options, instructions: locations() });
      expect(built.system).not.toContain("## HTML summary");
      expect(built.system).not.toContain("Use HTML by default for final task summaries");
      if (options.role === "worker") {
        expect(built.system).toContain("ordinary English Markdown");
      } else {
        expect(built.budget.parts.some((part) => part.id === "response-format")).toBe(false);
      }
    },
  );
});

describe("instruction hierarchy", () => {
  test("loads managed, user, project, local and nested sources in order", async () => {
    const cwd = await tempProject();
    try {
      const managedPath = join(cwd, "managed-AGENTS.md");
      const userPath = join(cwd, "user-AGENTS.md");
      const projectPath = join(cwd, "AGENTS.md");
      const localPath = join(cwd, "AGENTS.local.md");
      await writeFile(managedPath, "# Managed\nmanaged rule");
      await writeFile(userPath, "# User\nuser rule");
      await writeFile(projectPath, "# Project\nproject rule\n\n## Rules\n- project rule A");
      await writeFile(localPath, "# Local\nlocal rule");
      await mkdir(join(cwd, "packages", "app"), { recursive: true });
      await writeFile(join(cwd, "packages", "app", "AGENTS.md"), "# Nested\nnested rule");

      const built = await buildPrompt(cwd, {
        instructions: locations({
          managed: [managedPath],
          user: [userPath],
          project: [projectPath],
          local: [localPath],
          nested: true,
        }),
      });

      expect(built.instructions.sources.map((source) => source.kind)).toEqual([
        "managed",
        "user",
        "project",
        "local",
        "nested",
      ]);
      expect(built.instructions.sources.map((source) => source.path)).toEqual([
        managedPath,
        userPath,
        projectPath,
        localPath,
        join(cwd, "packages", "app", "AGENTS.md"),
      ]);
      expect(built.system).toContain("managed rule");
      expect(built.system).toContain("user rule");
      expect(built.system).toContain("project rule");
      expect(built.system).toContain("local rule");
      expect(built.system).toContain("nested rule");
      expect(built.system).toContain(`Applies to files under: ${join(cwd, "packages", "app")}`);
      expect(promptStamp(built, 24_000).instructions?.sources).toEqual(
        built.instructions.sources.map(({ kind, path }) => ({ kind, path })),
      );
      const instructions = built.instructions.text;
      expect(instructions.indexOf("managed rule")).toBeLessThan(instructions.indexOf("user rule"));
      expect(instructions.indexOf("user rule")).toBeLessThan(instructions.indexOf("project rule"));
      expect(instructions.indexOf("project rule")).toBeLessThan(instructions.indexOf("local rule"));
      expect(instructions.indexOf("local rule")).toBeLessThan(instructions.indexOf("nested rule"));
    } finally {
      await rm(cwd, { recursive: true, force: true });
    }
  });

  test("reports conflicting headings with both source paths and keeps project rules", async () => {
    const cwd = await tempProject();
    try {
      const managedPath = join(cwd, "managed-AGENTS.md");
      const projectPath = join(cwd, "AGENTS.md");
      await writeFile(
        managedPath,
        "# Layer\n\n```bash\n# comment\n```\n\n## Rules\n- managed uses tabs",
      );
      await writeFile(
        projectPath,
        "# Project\n\n```bash\n# comment\n```\n\n## Rules\n- project uses spaces",
      );

      const built = await buildPrompt(cwd, {
        instructions: locations({ managed: [managedPath], project: [projectPath] }),
      });

      expect(built.system).toContain("- managed uses tabs");
      expect(built.system).toContain("- project uses spaces");
      expect(
        built.instructions.conflicts.some(
          (conflict) =>
            conflict.heading === "Rules" &&
            conflict.paths[0] === managedPath &&
            conflict.paths[1] === projectPath,
        ),
      ).toBe(true);
      expect(built.instructions.conflicts.some((conflict) => conflict.heading === "comment")).toBe(
        false,
      );
    } finally {
      await rm(cwd, { recursive: true, force: true });
    }
  });
});

describe("prompt version", () => {
  test("changes with a rule and ignores whitespace-only edits", async () => {
    expect(promptVersion("Rule A")).not.toBe(promptVersion("Rule B"));
    expect(promptVersion("Rule A\n\n  more text")).toBe(promptVersion("Rule A more text"));

    const cwd = await tempProject();
    try {
      const projectPath = join(cwd, "AGENTS.md");
      const project = locations({ project: [projectPath] });
      await writeFile(projectPath, "# Rules\n- use tabs");
      const tabs = await buildPrompt(cwd, { instructions: project });
      await writeFile(projectPath, "# Rules\n- use spaces");
      const spaces = await buildPrompt(cwd, { instructions: project });
      await writeFile(projectPath, "# Rules\n- use tabs   \n\n");
      const whitespace = await buildPrompt(cwd, { instructions: project });

      expect(tabs.version).not.toBe(spaces.version);
      expect(whitespace.version).toBe(tabs.version);
      expect(tabs.system).toContain("- use tabs");
    } finally {
      await rm(cwd, { recursive: true, force: true });
    }
  });
});

describe("prompt budget", () => {
  test("trims optional sections with an explicit marker and keeps required rules", () => {
    const required = "R".repeat(400);
    const result = promptBudget({
      parts: [
        { id: "instructions", text: required, required: true },
        { id: "skills", text: "S".repeat(4_000) },
      ],
      maxTokens: 200,
    });

    expect(result.text).toContain(required);
    expect(result.text).toContain("chars omitted to fit the prompt budget");
    expect(result.trimmed).toEqual(["skills"]);
    expect(result.overBudget).toBe(false);
    expect(result.text.length).toBeLessThan(4_400);
  });

  test("keeps required rules whole when the cap cannot fit them", () => {
    const required = "R".repeat(500);
    const result = promptBudget({
      parts: [{ id: "instructions", text: required, required: true }],
      maxTokens: 10,
    });

    expect(result.text).toContain(required);
    expect(result.overBudget).toBe(true);
    expect(result.text).toContain("prompt budget exceeded");
  });

  test("counts tool schemas against the same cap without putting them in the prompt", () => {
    const base = "B".repeat(400);
    const skills = "S".repeat(2_000);
    const schemaText = "T".repeat(2_000);
    const withoutTools = promptBudget({
      parts: [
        { id: "base", text: base, required: true },
        { id: "skills", text: skills },
      ],
      maxTokens: 700,
    });
    const withTools = promptBudget({
      parts: [
        { id: "base", text: base, required: true },
        { id: "tool-schemas", text: schemaText, required: true, external: true },
        { id: "skills", text: skills },
      ],
      maxTokens: 700,
    });

    expect(withoutTools.trimmed).toEqual([]);
    expect(withTools.trimmed).toContain("skills");
    expect(withTools.externalTokens).toBeGreaterThan(0);
    expect(withTools.text).not.toContain(schemaText);
  });

  test("buildPrompt applies a configurable cap to base, instructions and sections", async () => {
    const cwd = await tempProject();
    try {
      await writeFile(join(cwd, "AGENTS.md"), "# Rules\nPROJECT RULE");
      const built = await buildPrompt(cwd, {
        instructions: locations({ project: [join(cwd, "AGENTS.md")] }),
        sections: [{ id: "skills", text: "S".repeat(100_000) }],
        maxPromptTokens: 1_200,
      });

      expect(built.system).toContain("PROJECT RULE");
      expect(built.system).toContain("prompt budget omitted: skills");
      expect(built.budget.omitted).toContain("skills");
      expect(
        (await buildSystemPrompt(cwd, ["one"], { instructions: locations() })).length,
      ).toBeGreaterThan(0);
    } finally {
      await rm(cwd, { recursive: true, force: true });
    }
  });

  test("a section that can shrink is never left out, whatever comes before it", () => {
    const list = (chars: number) => `NAMES ${"d".repeat(Math.max(0, Math.min(40_000, chars) - 6))}`;
    const budget = promptBudget({
      parts: [
        { id: "base", text: "BASE", required: true },
        { id: "map", text: "M".repeat(40_000) },
        { id: "skills", text: list(40_000), fit: list },
        { id: "mcp", text: `SERVERS${"s".repeat(40_000)}`, fit: () => "SERVERS" },
      ],
      maxTokens: 1_000,
    });
    expect(budget.text).toContain("NAMES");
    expect(budget.text).toContain("SERVERS");
    expect(budget.omitted).toEqual([]);
    expect(budget.overBudget).toBe(false);
  });

  test("places static optional sections before required dynamic environment and marks repo-map sessionFrozen", async () => {
    const budget = promptBudget({
      parts: [
        { id: "base", text: "BASE_RULE", required: true },
        {
          id: "environment",
          text: "# Environment\nDate: 2026-01-01",
          required: true,
          dynamic: true,
        },
        { id: "skills", text: "SKILL_CATALOG" },
        { id: "repo-map", text: "## Repository Map\n- a.ts", sessionFrozen: true },
      ],
      maxTokens: 2_000,
    });
    expect(budget.text.indexOf("SKILL_CATALOG")).toBeLessThan(budget.text.indexOf("# Environment"));
    expect(budget.text.indexOf("## Repository Map")).toBeLessThan(
      budget.text.indexOf("# Environment"),
    );
    expect(budget.blocks.at(-1)).toMatchObject({ dynamic: true });

    const cwd = await tempProject();
    try {
      await writeFile(join(cwd, "index.ts"), "export const answer = 42;\n");
      const built = await buildPrompt(cwd, {
        instructions: locations(),
        repoMap: true,
        sections: [{ id: "skills", text: "SKILL_SECTION" }],
      });
      expect(built.system.indexOf("SKILL_SECTION")).toBeLessThan(
        built.system.indexOf("# Environment"),
      );
      expect(built.system.indexOf("## Repository Map")).toBeLessThan(
        built.system.indexOf("# Environment"),
      );
      expect(built.systemStatic).toContain("## Repository Map");
      expect(built.systemDynamic).toContain("# Environment");
      expect(built.systemParts.some((part) => part.sessionFrozen === true)).toBe(true);
    } finally {
      await rm(cwd, { recursive: true, force: true });
    }
  });
});

describe("prompt stamp", () => {
  const tool = { name: "read", description: "read a file", parameters: { type: "object" } };

  test("names the exact prompt: whitespace keeps the version, tool schemas change the hash", async () => {
    const cwd = await tempProject();
    try {
      const plain = await buildPrompt(cwd, { instructions: locations(), sections: ["A  rule"] });
      const spaced = await buildPrompt(cwd, { instructions: locations(), sections: ["A rule\n"] });
      const withTools = await buildPrompt(cwd, {
        instructions: locations(),
        sections: ["A  rule"],
        tools: [tool],
      });
      const changedSchema = await buildPrompt(cwd, {
        instructions: locations(),
        sections: ["A  rule"],
        tools: [
          { ...tool, parameters: { type: "object", properties: { path: { type: "string" } } } },
        ],
      });

      expect(spaced.version).toBe(plain.version);
      expect(withTools.version).toBe(plain.version);
      expect(withTools.hash).not.toBe(plain.hash);
      expect(changedSchema.version).toBe(withTools.version);
      expect(changedSchema.hash).not.toBe(withTools.hash);
      expect(plain.base).toMatch(/^base-[0-9a-f]{12}$/);
      expect(plain.version).toMatch(/^v1-[0-9a-f]{16}$/);
    } finally {
      await rm(cwd, { recursive: true, force: true });
    }
  });

  test("records size and cuts per part, so a run shows what the model did not see", async () => {
    const cwd = await tempProject();
    try {
      for (const text of [
        "S".repeat(100_000),
        "S\n".repeat(30_000),
        "const x = [1];\n".repeat(8_000),
      ]) {
        const built = await buildPrompt(cwd, {
          instructions: locations(),
          sections: [{ id: "skills", text }],
          maxPromptTokens: 4_000,
        });
        const stamp = promptStamp(built, 4_000);
        expect(stamp.maxTokens).toBe(4_000);
        expect(stamp.parts.find((part) => part.id === "skills")?.trimmed).toBe(true);
        expect(stamp.overBudget).toBe(false);
        expect(stamp.tokens).toBeLessThanOrEqual(4_000);
        expect(stamp.tokens).toBeGreaterThan(3_000);
      }
      const tight = promptStamp(
        await buildPrompt(cwd, { instructions: locations(), maxPromptTokens: 500 }),
        500,
      );
      expect(tight.overBudget).toBe(true);
    } finally {
      await rm(cwd, { recursive: true, force: true });
    }
  });

  test("the default budget keeps a large AGENTS.md whole", async () => {
    const cwd = await tempProject();
    try {
      const rules = Array.from({ length: 600 }, (_, index) => `- rule ${index}: keep it`).join(
        "\n",
      );
      await writeFile(join(cwd, "AGENTS.md"), `# Rules\n${rules}\nLAST RULE`);
      const built = await buildPrompt(cwd, {
        instructions: locations({ project: [join(cwd, "AGENTS.md")] }),
      });
      expect(built.system).toContain("LAST RULE");
      expect(built.budget.trimmed).toEqual([]);
    } finally {
      await rm(cwd, { recursive: true, force: true });
    }
  });
});
