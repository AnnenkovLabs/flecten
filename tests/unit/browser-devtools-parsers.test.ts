import { expect, test } from "bun:test";
import { HeapGraph } from "../../src/browser/devtools/heap-graph";
import { HeapParser } from "../../src/browser/devtools/heap-parse";
import { originalPosition, parseSourceMap } from "../../src/browser/devtools/sourcemap";

test("source map positions, with negative and multi-digit VLQ fields", () => {
  // Line 1: column 0 -> a:1:1, column 4 -> a:21:3. Line 2: column 2 -> b:2:1.
  const map = parseSourceMap(
    JSON.stringify({ sources: ["a.ts", "b.ts"], mappings: "AAAA,IAoBE;ECnBF" }),
  );
  if (!map) throw new Error("not parsed");
  expect(originalPosition(map, 0, 3)).toEqual({ source: "a.ts", line: 0, column: 0 });
  expect(originalPosition(map, 0, 9)).toEqual({ source: "a.ts", line: 20, column: 2 });
  expect(originalPosition(map, 1, 2)).toEqual({ source: "b.ts", line: 1, column: 0 });
  expect(originalPosition(map, 5, 0)).toBeUndefined();
});

test("a heap snapshot cut into small pieces parses, retains and explains", () => {
  // root -> window (shortcut) -> holder -> leaf, plus a weak edge root -> leaf.
  const snapshot = JSON.stringify({
    snapshot: {
      meta: {
        node_fields: ["type", "name", "id", "self_size", "edge_count", "detachedness"],
        node_types: [["synthetic", "object", "native"]],
        edge_fields: ["type", "name_or_index", "to_node"],
        edge_types: [["property", "element", "weak"]],
      },
      node_count: 4,
      edge_count: 4,
    },
    nodes: [0, 0, 1, 0, 2, 0, 1, 1, 3, 10, 1, 0, 1, 2, 5, 20, 1, 0, 2, 3, 7, 70, 0, 2],
    edges: [1, 0, 6, 2, 4, 18, 0, 2, 12, 0, 5, 18],
    trace_function_infos: [],
    strings: ["", "Window", "Holder", "HTMLDivElement", "weak", "item"],
  });
  const parser = new HeapParser();
  for (let at = 0; at < snapshot.length; at += 7) parser.write(snapshot.slice(at, at + 7));
  const graph = new HeapGraph(parser.end());
  expect([...graph.retained()]).toEqual([100, 100, 90, 70]);
  expect(graph.classes().find((item) => item.name === "HTMLDivElement")?.detached).toBe(1);
  expect(graph.path(3)).toEqual(["Window .Holder", "Holder .item", "HTMLDivElement @7"]);
});
