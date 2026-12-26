import { z } from "zod";

const Meta = z.object({
  snapshot: z.object({
    meta: z.object({
      node_fields: z.array(z.string()),
      node_types: z.array(z.unknown()),
      edge_fields: z.array(z.string()),
      edge_types: z.array(z.unknown()),
    }),
    node_count: z.number().int().nonnegative(),
    edge_count: z.number().int().nonnegative(),
  }),
});

export interface HeapData {
  nodeFields: string[];
  nodeTypes: string[];
  edgeFields: string[];
  edgeTypes: string[];
  nodes: Uint32Array;
  edges: Uint32Array;
  strings: string[];
}

type Stage = "header" | "nodes" | "to-edges" | "edges" | "to-strings" | "strings";

const typeNames = (types: unknown[]) => z.array(z.string()).parse(types[0]);

/** Reads a V8 heap snapshot piece by piece, numbers straight into typed arrays. */
export class HeapParser {
  private stage: Stage = "header";
  private pending = "";
  private readonly rest: string[] = [];
  private data: Omit<HeapData, "strings"> | undefined;
  private target: Uint32Array = new Uint32Array(0);
  private filled = 0;
  private value = 0;
  private digits = false;

  write(chunk: string): void {
    let text = chunk;
    while (text) {
      if (this.stage === "header") text = this.header(text);
      else if (this.stage === "nodes" || this.stage === "edges") text = this.numbers(text);
      else if (this.stage === "to-edges") text = this.seek(text, '"edges":[', "edges");
      else if (this.stage === "to-strings") text = this.seek(text, '"strings":[', "strings");
      else {
        this.rest.push(text);
        text = "";
      }
    }
  }

  private header(chunk: string): string {
    this.pending += chunk;
    const at = this.pending.indexOf('"nodes":[');
    if (at < 0) return "";
    const head = this.pending.slice(0, at).trimEnd();
    const { snapshot } = Meta.parse(JSON.parse(`${head.slice(0, head.lastIndexOf(","))}}`));
    const { meta } = snapshot;
    this.data = {
      nodeFields: meta.node_fields,
      nodeTypes: typeNames(meta.node_types),
      edgeFields: meta.edge_fields,
      edgeTypes: typeNames(meta.edge_types),
      nodes: new Uint32Array(snapshot.node_count * meta.node_fields.length),
      edges: new Uint32Array(snapshot.edge_count * meta.edge_fields.length),
    };
    const rest = this.pending.slice(at + '"nodes":['.length);
    this.pending = "";
    this.stage = "nodes";
    this.target = this.data.nodes;
    return rest;
  }

  private numbers(text: string): string {
    for (let i = 0; i < text.length; i += 1) {
      const code = text.charCodeAt(i);
      if (code >= 48 && code <= 57) {
        this.value = this.value * 10 + code - 48;
        this.digits = true;
        continue;
      }
      if (this.digits) this.target[this.filled++] = this.value;
      this.value = 0;
      this.digits = false;
      if (code === 93) {
        this.stage = this.stage === "nodes" ? "to-edges" : "to-strings";
        this.filled = 0;
        return text.slice(i + 1);
      }
    }
    return "";
  }

  private seek(chunk: string, key: string, next: "edges" | "strings"): string {
    this.pending += chunk;
    const at = this.pending.indexOf(key);
    if (at < 0) {
      this.pending = this.pending.slice(-key.length);
      return "";
    }
    const rest = this.pending.slice(at + key.length);
    this.pending = "";
    this.stage = next;
    if (next === "edges" && this.data) this.target = this.data.edges;
    return rest;
  }

  end(): HeapData {
    const text = this.rest.join("");
    if (!this.data || this.stage !== "strings")
      throw new Error("The heap snapshot ended early. Take it again.");
    const strings = z
      .array(z.string())
      .parse(JSON.parse(`[${text.slice(0, text.lastIndexOf("]"))}]`));
    return { ...this.data, strings };
  }
}
