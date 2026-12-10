// Temporary diagnostics for the Review pull request (#3). This branch replaces the "test"
// script with this file so that the existing CI publishes the output of the type check, the
// linter and two failing tests as annotations: job logs need a session, annotations do not.
// It never ships: the branch only exists for a draft pull request that is closed afterwards.
import { spawnSync } from "node:child_process";

const CHUNK = 3000;
const KINDS = ["notice", "warning", "error"];
const MARK = " \u23ce ";

if (process.argv.length > 2 || (process.platform !== "linux" && process.platform !== "win32")) {
  console.log("probe: nothing to do in this job");
  process.exit(0);
}

function run(command, timeout = 600_000) {
  const result = spawnSync(command[0], command.slice(1), {
    encoding: "utf8",
    maxBuffer: 512 * 1024 * 1024,
    timeout,
    env: { ...process.env, NO_COLOR: "1", FORCE_COLOR: "0" },
  });
  const raw = `${result.stdout ?? ""}\n${result.stderr ?? ""}`;
  const text = raw.replace(/\u001b\[[0-9;?]*[A-Za-z]/g, "").split("\r").join("");
  const status = result.error ? `spawn-error ${result.error.message}` : `exit ${result.status}`;
  console.log(`\n### ${command.join(" ")} -> ${status}`);
  for (const line of text.split("\n").slice(-150)) console.log(`| ${line}`);
  return { text, status };
}

function flat(text) {
  return text
    .split("\n")
    .map((line) => line.trimEnd())
    .filter((line) => line.length > 0)
    .join(MARK);
}

function head(text, size) {
  const value = flat(text);
  return value.length > size ? `${value.slice(0, size)} [cut ${value.length - size}]` : value;
}

function tail(text, size) {
  const value = flat(text);
  return value.length > size ? `[cut ${value.length - size}] ${value.slice(-size)}` : value;
}

function pieces(text) {
  const out = [];
  for (let at = 0; at < text.length; at += CHUNK) out.push(text.slice(at, at + CHUNK));
  return out;
}

const sections = [];
const add = (name, status, body) => sections.push(`## ${name} [${status}] ${body}`);

function publish() {
  const parts = [];
  const report = pieces(sections.join(`${MARK}${MARK}`));
  report.forEach((part, index) => parts.push(`PROBE report ${index + 1}/${report.length} ${part}`));
  console.log("");
  parts.slice(0, 30).forEach((part, index) => {
    const kind = KINDS[Math.floor(index / 10)];
    const safe = part.split("%").join("%25").split("\n").join("%0A");
    console.log(`::${kind} title=probe-${index + 1}::${safe}`);
  });
  console.log(`probe: ${parts.length} annotation(s), ${Math.min(parts.length, 30)} published`);
}

if (process.platform === "win32") {
  const suite = run(
    ["bun", "test", "--timeout", "20000", "tests/unit", "tests/integration", "tests/smoke.test.ts"],
    1_500_000,
  );
  const lines = suite.text.split("\n");
  const failedAt = [];
  lines.forEach((line, index) => {
    if (line.startsWith("(fail)")) failedAt.push(index);
  });
  const totals = lines.filter((line) => {
    const text = line.trim();
    return text.endsWith(" pass") || text.endsWith(" fail") || text.startsWith("Ran ");
  });
  const files = [];
  let current = "";
  lines.forEach((line) => {
    const text = line.trim();
    if (text.endsWith(".test.ts:")) current = text.split("::group::").join("");
    if (line.startsWith("(fail)") && !files.includes(current)) files.push(current);
  });
  add("windows", suite.status, flat([...totals, ...failedAt.map((index) => lines[index])].join("\n")));
  add("windows-files", "", flat(files.join("\n")));
  failedAt.slice(0, 14).forEach((index, order) => {
    const from = Math.max(0, index - 45);
    add(`windows-fail-${order + 1}`, "", tail(lines.slice(from, index + 1).join("\n"), 4200));
  });
  publish();
  process.exit(0);
}

const PROBE_ONLY = ["zz-review-shots", "playwright.config.ts", ".probe/"];
const real = (line) => !PROBE_ONLY.some((path) => line.includes(path));

const targeted = run([
  "bun",
  "test",
  "--timeout",
  "20000",
  "tests/integration/agent.test.ts",
  "tests/integration/module-platform.test.ts",
]);
add("targeted", targeted.status, tail(targeted.text, 2600));

const tsc = run(["node", "node_modules/@typescript/native/bin/tsc", "--noEmit"]);
add("tsc", tsc.status, head(tsc.text, 2500));

const svelte = run([
  "bunx",
  "svelte-check",
  "--workspace",
  "ui",
  "--tsgo",
  "--output",
  "machine",
  "--threshold",
  "error",
]);
add("svelte-check", svelte.status, `${head(svelte.text, 2500)} ... ${tail(svelte.text, 300)}`);

const biome = run(["bunx", "biome", "check", ".", "--reporter=github", "--max-diagnostics=200"]);
const biomeLines = biome.text.split("\n");
const biomeErrors = biomeLines.filter((line) => line.startsWith("::error") && real(line));
add(
  "biome",
  biome.status,
  `${biomeErrors.length} error line(s) ${head(biomeErrors.join("\n"), 3000)} ... ${tail(biomeLines.slice(-12).join("\n"), 900)}`,
);

const rules = run(["bun", "scripts/check-rules.mjs"]);
add("rules", rules.status, head(rules.text, 2000));

const docs = run(["bun", "scripts/docs-check.mjs"]);
add("docs-check", docs.status, tail(docs.text, 1200));

run(["bunx", "biome", "check", "--write", "."]);
const stat = run(["git", "diff", "--stat"]);
add("biome-write-stat", stat.status, head(stat.text, 1500));
const patch = run([
  "git",
  "diff",
  "--",
  ".",
  ":(exclude)tests/e2e/zz-review-shots.spec.ts",
  ":(exclude)playwright.config.ts",
  ":(exclude).probe",
]);
add("biome-write-diff", patch.status, head(patch.text, 9000));
run(["git", "checkout", "--", "."]);

const coverage = run(
  [
    "bun",
    "test",
    "--timeout",
    "20000",
    "tests/unit",
    "tests/integration",
    "tests/smoke.test.ts",
    "--coverage",
    "--coverage-reporter=text",
  ],
  900_000,
);
const coverageLines = coverage.text.split("\n");
const rows = coverageLines
  .filter((line) => line.includes("|") && (line.includes("All files") || line.includes("review")))
  .map((line) => line.split("|").slice(0, 3).join("|"));
const failed = coverageLines.filter((line) => line.startsWith("(fail)"));
const totals = coverageLines.filter((line) => {
  const text = line.trim();
  return text.endsWith(" pass") || text.endsWith(" fail") || text.startsWith("Ran ");
});
add("coverage", coverage.status, head([...totals, ...failed, ...rows].join("\n"), 6000));

publish();
