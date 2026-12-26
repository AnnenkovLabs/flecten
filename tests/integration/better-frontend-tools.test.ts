import { expect, test } from "bun:test";
import { join, resolve } from "node:path";
import { z } from "zod";

const moduleRoot = resolve(import.meta.dir, "../../.agents/modules/better-frontend");
// The runtime is plain JavaScript loaded by path, as the module host does it.
const { default: start } = await import(join(moduleRoot, "runtime.mjs"));

type Reply = { content: Array<{ text: string }> };
interface Registered {
  schema: z.ZodType;
  run: (args: unknown) => Promise<Reply>;
}
function tools() {
  const registered = new Map<string, Registered>();
  start({
    server: {
      registerTool: (name: string, config: { inputSchema: z.ZodType }, run: Registered["run"]) =>
        registered.set(name, { schema: config.inputSchema, run }),
    },
    z,
    moduleRoot,
  });
  return async (name: string, args: unknown) => {
    const tool = registered.get(name);
    if (!tool) throw new Error(`Missing tool ${name}`);
    return (await tool.run(tool.schema.parse(args))).content.map((item) => item.text).join("\n");
  };
}

test("every step returns its own guides in one inline result", async () => {
  const call = tools();
  for (const work of ["site", "app", "component", "review"]) {
    const seen = new Set<string>();
    for (const step of ["plan", "build", "motion", "finish"]) {
      const text = await call("guides", { work, step });
      expect(text.length).toBeLessThan(40_000);
      const titles = text.split("\n").filter((line) => line.startsWith("# "));
      expect(titles.length).toBeGreaterThan(0);
      for (const title of titles) {
        expect(seen.has(title)).toBe(false);
        seen.add(title);
      }
    }
  }
  await expect(call("guides", { work: "site" })).rejects.toThrow("work and step together");
  await expect(call("guides", {})).rejects.toThrow("or topics");
});

test("contrast matches the published reference values and rejects unknown colours", async () => {
  const call = tools();
  const table = await call("contrast", {
    pairs: [
      { foreground: "#888", background: "#fff" },
      { foreground: "#fff", background: "#888" },
      { foreground: "oklch(1 0 0)", background: "oklch(0 0 0)" },
    ],
  });
  expect(table).toContain("| #888 | #fff | 3.54 | 63 |");
  expect(table).toContain("| #fff | #888 | 3.54 | -69 |");
  expect(table).toContain("| 21 | -108 |");
  await expect(
    call("contrast", { pairs: [{ foreground: "nope", background: "#fff" }] }),
  ).rejects.toThrow("Cannot read the colour");
});
