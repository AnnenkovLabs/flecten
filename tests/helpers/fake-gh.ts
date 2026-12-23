import { chmod, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { z } from "zod";

interface Answers {
  auth?: Record<string, number>;
  graphql?: Record<string, unknown>;
}

const call = z.object({
  args: z.array(z.string()),
  body: z.object({ query: z.string(), variables: z.record(z.string(), z.unknown()) }).nullable(),
});

export async function fakeGh(initial: Answers = {}) {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-fake-gh-"));
  const answers = join(cwd, "answers.json");
  const calls = join(cwd, "calls.jsonl");
  const executable = join(cwd, "gh");
  await writeFile(
    executable,
    `#!${process.execPath}
import { appendFileSync, readFileSync } from "node:fs";
const args = process.argv.slice(2);
const answers = JSON.parse(readFileSync(${JSON.stringify(answers)}, "utf8"));
const input = readFileSync(0, "utf8");
const body = input ? JSON.parse(input) : null;
appendFileSync(${JSON.stringify(calls)}, JSON.stringify({ args, body }) + "\\n");
if (args[0] === "auth") {
  const host = args[args.indexOf("--hostname") + 1];
  process.exit(answers.auth?.[host] ?? 0);
}
const match = Object.entries(answers.graphql ?? {}).find(([key]) => body?.query.includes(key));
if (!match) {
  process.stdout.write('HTTP/1.1 404 Not Found\\r\\nContent-Type: application/json\\r\\n\\r\\n{"message":"No fake response"}');
  process.exit(1);
}
process.stdout.write("HTTP/1.1 200 OK\\r\\nContent-Type: application/json\\r\\n\\r\\n" +
  JSON.stringify({ data: match[1] }));
`,
    { mode: 0o700 },
  );
  await chmod(executable, 0o700);
  await writeFile(calls, "");
  await writeFile(answers, JSON.stringify(initial));
  const previousPath = process.env.PATH;
  process.env.PATH = [cwd, previousPath]
    .filter(Boolean)
    .join(process.platform === "win32" ? ";" : ":");
  return {
    cwd,
    async configure(value: Answers) {
      await writeFile(answers, JSON.stringify(value));
    },
    async calls() {
      return (await readFile(calls, "utf8"))
        .trimEnd()
        .split("\n")
        .filter(Boolean)
        .map((line) => call.parse(JSON.parse(line)));
    },
    async dispose() {
      if (previousPath === undefined) delete process.env.PATH;
      else process.env.PATH = previousPath;
      await rm(cwd, { force: true, recursive: true });
    },
  };
}
