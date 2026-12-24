import { afterAll, beforeAll, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { z } from "zod";
import { moduleFixture } from "../helpers/modules";

const moduleRoot = resolve(import.meta.dir, "../../.agents/modules/better-frontend");
// The runtime is plain JavaScript loaded by path, as the module host does it.
const { default: start } = await import(join(moduleRoot, "runtime.mjs"));
const PREFIX = "mcp_module_better-frontend__runtime_";
const REMINDER = "no guide is in the context";

// Hooks run in a child process, so the cache folder is redirected through the environment.
let cache: string;
const previousHome = process.env.HOME;
beforeAll(async () => {
  cache = await mkdtemp(join(tmpdir(), "better-frontend-home-"));
  process.env.HOME = cache;
});
afterAll(async () => {
  if (previousHome === undefined) delete process.env.HOME;
  else process.env.HOME = previousHome;
  await rm(cache, { recursive: true, force: true });
});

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

test("the agent loads the core on activation, guides per step and one reminder when it skips them", async () => {
  const f = await moduleFixture({ modules: [moduleRoot], write: "allow" });
  try {
    await f.app.acceptTrust();
    const write = (path: string) => ({ name: "write", args: { path, content: "p{}\n" } });
    const calls = [
      { name: "module", args: { operation: "activate", name: "better-frontend" } },
      write("notes.md"),
      write("a.css"),
      write("b.css"),
      {
        name: "module",
        args: {
          operation: "call",
          name: "better-frontend",
          tool: `${PREFIX}guides`,
          arguments: { work: "component", step: "plan" },
        },
      },
    ];
    f.script((_input, index) => calls[index] ?? "<complete>Done.</complete>");
    await f.app.session.send({ type: "run", sessionId: "frontend", prompt: "Build a picker" });
    const reminders = f.requests.map(
      (request) => JSON.stringify(request).split(REMINDER).length - 1,
    );
    expect(JSON.stringify(f.requests[1])).toContain("the control follows the nature of the data");
    expect(reminders).toEqual([0, 0, 0, 1, 1, 1]);
    expect(JSON.stringify(f.requests[4])).not.toContain("Cover test");
    expect(JSON.stringify(f.requests[5])).toContain("Cover test");
  } finally {
    await f.close();
    await rm(f.cwd, { recursive: true, force: true });
  }
});
