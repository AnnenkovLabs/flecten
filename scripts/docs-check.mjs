#!/usr/bin/env bun
// Compares the documents with the sources they describe. What only the running core knows is
// checked by its tests: the command table (crates/app/src/sidecar/tests.rs), the settings examples
// and the safe defaults (crates/config/tests/docs.rs).
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import {
  parseJsonBlocks,
  parseProtocolCommands,
  parseTableNames,
  parseToolNames,
} from "./docs/markdown.mjs";
import {
  extractUnionMembers,
  objectLiteralStrings,
  rustJsonStrings,
  rustNames,
} from "./docs/source.mjs";

const REPO = new URL("../", import.meta.url);
const PROTOCOL_DOC = "docs/PROTOCOL.md";
const DAEMON_DOC = "docs/DAEMON.md";
const TOOLS_DOC = "docs/TOOLS.md";
const SECURITY_DOC = "docs/SECURITY.md";
const COMMANDS = "shell/agent-commands.json";
const EVENTS = "crates/events/src/event/kind.rs";
const PROBLEMS = "crates/daemon-core/src/problem.rs";
const WINDOW = "ui/src/lib/agent-protocol.ts";
/** Files whose JSON goes to a window as it is written. */
const WRAPPERS = "crates/app/src/sidecar, crates/daemon-core/src/wire.rs or shell/main.mjs";
/** Envelope fields any command may carry on the wire; the window's command type does not list them. */
const TRANSPORT_FIELDS = new Set(["sessionId", "requestId"]);
/** Told only to other parts of the daemon. */
const INTERNAL = new Set(["runtime.exhausted"]);

const read = (path) => readFile(new URL(path, REPO), "utf8");
const list = (pattern) =>
  Array.fromAsync(new Bun.Glob(pattern).scan(fileURLToPath(REPO))).then((paths) =>
    paths.map((path) => path.replaceAll("\\", "/")).sort(),
  );

export function compareDocumented(kind, documented, actual, docPath, sourcePath) {
  const known = new Set(actual);
  return documented
    .filter((name) => !known.has(name))
    .map((name) => `${docPath}: documented ${kind} "${name}" is not in ${sourcePath}`);
}

/** Names the code has but the document does not: the other half of compareDocumented. */
export function compareMissing(kind, documented, actual, docPath, sourcePath) {
  const known = new Set(documented);
  return actual
    .filter((name) => !known.has(name))
    .map((name) => `${docPath}: ${kind} "${name}" from ${sourcePath} is not documented`);
}

/** The names that the core or the shell writes somewhere. */
async function writtenAnywhere(names, shell) {
  const left = new Set(names);
  for (const path of await list("crates/*/src/**/*.rs")) {
    if (left.size === 0) break;
    const source = await read(path);
    for (const name of left) if (source.includes(`"${name}"`)) left.delete(name);
  }
  return names.filter((name) => !left.has(name) || shell.includes(name));
}

function isObject(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

async function checkProtocol(ts, issues) {
  const [doc, commands, events, shellSource, windowSource] = await Promise.all([
    read(PROTOCOL_DOC),
    read(COMMANDS).then(JSON.parse),
    read(EVENTS),
    read("shell/main.mjs"),
    read(WINDOW),
  ]);
  const wrappers = [
    ...(await list("crates/app/src/sidecar/*.rs")).filter((path) => !path.endsWith("/tests.rs")),
    "crates/daemon-core/src/wire.rs",
  ];
  const core = await Promise.all(wrappers.map(read));
  const counts = [];
  /** Both directions: a documented name exists, and `actual` is documented. */
  const compare = (kind, documented, existing, actual, source) => {
    issues.push(
      ...compareDocumented(kind, documented, existing, PROTOCOL_DOC, source),
      ...compareMissing(kind, documented, actual, PROTOCOL_DOC, source),
    );
    counts.push(`${kind}s ${documented.length}`);
  };

  compare("command", parseProtocolCommands(doc), commands, commands, COMMANDS);
  const eventNames = rustNames(events, "event_kinds!", /^ {4}"([^"]+)" [A-Z]/gm);
  if (eventNames.length === 0) issues.push(`${EVENTS}: no events were found`);
  compare("event", parseTableNames(doc, "Events"), eventNames, eventNames, EVENTS);
  for (const [kind, heading, key] of [
    ["service message", "Service messages", "type"],
    ["error code", "Errors", "code"],
  ]) {
    const shell = objectLiteralStrings(ts, shellSource, "shell/main.mjs", key, "sendToRenderer");
    const written = new Set([...core.flatMap((source) => rustJsonStrings(source, key)), ...shell]);
    const documented = parseTableNames(doc, heading);
    compare(
      kind,
      documented,
      await writtenAnywhere(documented, shell),
      [...written].filter((name) => !eventNames.includes(name) && !INTERNAL.has(name)),
      WRAPPERS,
    );
  }

  const windowCommands = extractUnionMembers(ts, windowSource, "AgentCommand", WINDOW);
  for (const block of parseJsonBlocks(doc)) {
    if (block.error || !isObject(block.value)) continue;
    const allowed = windowCommands.get(block.value.type);
    for (const field of allowed ? Object.keys(block.value) : [])
      if (!allowed.has(field) && !TRANSPORT_FIELDS.has(field))
        issues.push(
          `${PROTOCOL_DOC}:${block.line}: command "${block.value.type}" field "${field}" is not in AgentCommand`,
        );
  }
  return counts;
}

/** The HTTP refusals of the daemon are a list of their own: clients branch on these codes. */
async function checkProblems(issues) {
  const documented = parseTableNames(await read(DAEMON_DOC), "Problems");
  const codes = rustNames(await read(PROBLEMS), "ProblemCode", / = "([^"]+)"/g);
  issues.push(
    ...compareDocumented("problem code", documented, codes, DAEMON_DOC, PROBLEMS),
    ...compareMissing("problem code", documented, codes, DAEMON_DOC, PROBLEMS),
  );
  return `problem codes ${documented.length}`;
}

async function checkTools(issues) {
  const files = await list("schemas/tools/*.json");
  const tools = await Promise.all(files.map((path) => read(path).then(JSON.parse)));
  const documented = parseToolNames(await read(TOOLS_DOC));
  const names = tools.map((tool) => tool.name);
  issues.push(...compareDocumented("tool", documented, names, TOOLS_DOC, "schemas/tools"));
  const write = tools.find((tool) => tool.name === "write");
  if (write?.parameters?.properties?.why === undefined)
    issues.push(`${SECURITY_DOC}: write must accept "why" for paths outside the project`);
  return `tools ${documented.length}`;
}

async function checkExamples(issues) {
  let count = 0;
  for (const path of [PROTOCOL_DOC, DAEMON_DOC, "docs/EXTENSIONS.md"])
    for (const block of parseJsonBlocks(await read(path))) {
      count += 1;
      if (block.error) issues.push(`${path}:${block.line}: invalid JSON example (${block.error})`);
    }
  return `examples ${count}`;
}

async function run() {
  const { default: ts } = await import("typescript");
  const issues = [];
  const counts = [
    ...(await checkProtocol(ts, issues)),
    await checkProblems(issues),
    await checkTools(issues),
    await checkExamples(issues),
  ].join(", ");
  if (issues.length === 0) {
    console.log(`docs-check: pass (${counts})`);
    return 0;
  }
  console.error(`docs-check: ${issues.length} mismatch(es) (${counts})`);
  for (const issue of issues) console.error(`  ${issue}`);
  return 1;
}

if (import.meta.main) {
  run()
    .then((code) => process.exit(code))
    .catch((error) => {
      console.error(
        `docs-check: ${error instanceof Error ? (error.stack ?? error.message) : error}`,
      );
      process.exit(1);
    });
}
