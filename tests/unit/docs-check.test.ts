import { describe, expect, test } from "bun:test";
import ts from "typescript";

type Compare = (
  kind: string,
  documented: string[],
  actual: string[],
  docPath: string,
  sourcePath: string,
) => string[];

const { compareDocumented, compareMissing } = require("../../scripts/docs-check.mjs") as {
  compareDocumented: Compare;
  compareMissing: Compare;
};
const { parseJsonBlocks, parseProtocolCommands, parseTableNames, parseToolNames } =
  require("../../scripts/docs/markdown.mjs") as {
    parseJsonBlocks(markdown: string): Array<{ line: number; value?: unknown; error?: string }>;
    parseProtocolCommands(markdown: string): string[];
    parseTableNames(markdown: string, heading: string): string[];
    parseToolNames(markdown: string): string[];
  };
const { extractUnionMembers, objectLiteralStrings, rustJsonStrings, rustNames } =
  require("../../scripts/docs/source.mjs") as {
    extractUnionMembers(
      ts: unknown,
      source: string,
      typeName: string,
      fileName: string,
      referencedSources?: Array<{ source: string; fileName: string }>,
    ): Map<string, Set<string>>;
    objectLiteralStrings(
      ts: unknown,
      source: string,
      fileName: string,
      key: string,
      callee?: string,
    ): string[];
    rustJsonStrings(source: string, key: string): string[];
    rustNames(source: string, opening: string, entry: RegExp): string[];
  };

const protocolDoc = [
  "## Commands",
  "",
  "`run` starts a session.",
  "",
  "`stop` requests a stop.",
  "",
  "```json",
  '{ "type": "run", "prompt": "hello" }',
  "```",
  "",
  "| Command | Fields |",
  "|---|---|",
  "| `queue.add` | `text` |",
  "",
  "## Events",
  "",
  "`ghost` is not a command.",
  "",
  "| Event | Payload |",
  "|---|---|",
  "| `turn.started` | `turn` |",
  "| `usage` | `usage` |",
  "| no code | row without a name |",
  "",
  "## Errors",
  "",
  "| `cancelled` | task stopped |",
].join("\n");

const toolsDoc = [
  "| Tool | Arguments |",
  "|---|---|",
  "| `read` | `path` |",
  "| `write` | `path`, `content` |",
].join("\n");

describe("docs-check parser", () => {
  test("follows named event unions including shared child envelopes", () => {
    const events = extractUnionMembers(
      ts,
      'type Event = Leaf | Child<Leaf>; type Leaf = { type: "message.delta"; text: string };',
      "Event",
      "events.ts",
      [{ source: 'type Child<T> = { type: "subagent.event"; event: T };', fileName: "shared.ts" }],
    );
    expect([...events.keys()]).toEqual(["message.delta", "subagent.event"]);
  });
  test("extracts commands only from the protocol commands section", () => {
    expect(parseProtocolCommands(protocolDoc)).toEqual(["run", "stop", "queue.add"]);
  });

  test("reads table names of one section only", () => {
    expect(parseTableNames(protocolDoc, "Events")).toEqual(["turn.started", "usage"]);
    expect(parseTableNames(protocolDoc, "Errors")).toEqual(["cancelled"]);
    expect(parseTableNames(protocolDoc, "Missing")).toEqual([]);
  });

  test("extracts documented tool names from the table", () => {
    expect(parseToolNames(toolsDoc)).toEqual(["read", "write"]);
  });

  test("parses fenced json blocks with their line numbers", () => {
    const blocks = parseJsonBlocks(protocolDoc);
    expect(blocks).toHaveLength(1);
    expect(blocks[0]?.line).toBe(7);
    expect(blocks[0]?.value).toEqual({ type: "run", prompt: "hello" });
  });

  test("names what only one side has", () => {
    const [doc, source] = ["docs/PROTOCOL.md", "kind.rs"];
    expect(compareDocumented("command", ["run"], ["run", "stop"], doc, source)).toEqual([]);
    expect([
      ...compareDocumented("command", ["run", "ghost"], ["run"], doc, source),
      ...compareMissing("event", ["usage"], ["usage", "budget"], doc, source),
    ]).toEqual([
      'docs/PROTOCOL.md: documented command "ghost" is not in kind.rs',
      'docs/PROTOCOL.md: event "budget" from kind.rs is not documented',
    ]);
  });
});

describe("docs-check source readers", () => {
  const source = [
    'type Event = { type: "x.started"; id: string } | { type: "x.done"; ok: boolean };',
    'write({ type: "status", code: "boot" });',
    'const menu = [{ type: "separator" }];',
    'send({ type: "agent.exit", code: null });',
    'send(flag ? { type: "response", ok: false } : { type: "error", code: "protocol" });',
  ].join("\n");

  test("reads an object union by its literals", () => {
    const members = extractUnionMembers(ts, source, "Event", "x.ts");
    expect([...members.keys()]).toEqual(["x.started", "x.done"]);
    expect([...(members.get("x.done") ?? [])]).toEqual(["type", "ok"]);
  });

  test("collects literal values, optionally only inside one function's arguments", () => {
    expect(objectLiteralStrings(ts, source, "x.ts", "type")).toEqual([
      "status",
      "separator",
      "agent.exit",
      "response",
      "error",
    ]);
    expect(objectLiteralStrings(ts, source, "x.mjs", "type", "send")).toEqual([
      "agent.exit",
      "response",
      "error",
    ]);
    expect(objectLiteralStrings(ts, source, "x.mjs", "code", "send")).toEqual(["protocol"]);
  });

  test("reads declared names and written messages from Rust, without its tests", () => {
    const rust = [
      "macro_rules! event_kinds { () => {} }",
      "",
      "event_kinds! {",
      '    "usage" Usage { usage: Usage },',
      '    "guard.stuck" GuardStuck,',
      "}",
      'send(json!({ "type": "stream.hello" }));',
      'fields.insert("type".into(), "status".into());',
      "#[cfg(test)]",
      'let wrong = json!({ "type": "ghost" });',
    ].join("\n");
    const names = rustNames(rust, "event_kinds!", /^ {4}"([^"]+)" [A-Z]/gm);
    expect(names).toEqual(["usage", "guard.stuck"]);
    expect(rustJsonStrings(rust, "type")).toEqual(["stream.hello", "status"]);
  });
});
