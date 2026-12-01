import { extname } from "node:path";
import { parser } from "@lezer/javascript";
import type { CodeSymbol } from "./code-symbols";

export type AstSymbol = CodeSymbol & {
  readonly exported: boolean;
  readonly signature: string;
};

const JS_TS_EXTENSIONS = new Set([".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"]);

const TS_PARSER = parser.configure({ dialect: "ts" });
const TSX_PARSER = parser.configure({ dialect: "ts jsx" });
const JS_PARSER = parser.configure({ dialect: "jsx" });
const DECLARATIONS = new Set([
  "FunctionDeclaration",
  "ClassDeclaration",
  "InterfaceDeclaration",
  "TypeAliasDeclaration",
  "EnumDeclaration",
  "VariableDeclaration",
]);

type SyntaxNode = ReturnType<typeof TS_PARSER.parse>["topNode"];

/** TypeScript for .ts/.mts/.cts, TSX for .tsx, plain JavaScript with JSX for the rest. */
function parserFor(filePath: string) {
  const extension = extname(filePath).toLowerCase();
  if (extension === ".tsx") return TSX_PARSER;
  if (extension === ".ts" || extension === ".mts" || extension === ".cts") return TS_PARSER;
  return JS_PARSER;
}
const MAX_SIGNATURE_CHARS = 180;

export function isJsTsFile(filePath: string): boolean {
  return JS_TS_EXTENSIONS.has(extname(filePath).toLowerCase());
}

function buildLineStarts(source: string): number[] {
  const starts = [0];
  for (let i = 0; i < source.length; i += 1) {
    if (source.charCodeAt(i) === 10) starts.push(i + 1);
  }
  return starts;
}

function offsetToLine(lineStarts: readonly number[], offset: number): number {
  let lo = 0;
  let hi = lineStarts.length - 1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    const start = lineStarts[mid] ?? 0;
    if (start <= offset) lo = mid + 1;
    else hi = mid - 1;
  }
  return Math.max(1, hi + 1);
}

function collapseSpaces(text: string): string {
  let out = "";
  let inSpace = false;
  for (let i = 0; i < text.length; i += 1) {
    const ch = text[i] ?? "";
    const code = text.charCodeAt(i);
    const ws = code === 32 || code === 9 || code === 10 || code === 13;
    if (ws) {
      if (out.length > 0) inSpace = true;
      continue;
    }
    if (inSpace) {
      out += " ";
      inSpace = false;
    }
    out += ch;
  }
  return out;
}

function extractHeaderSignature(
  source: string,
  from: number,
  to: number,
  stopAtEquals: boolean,
): string {
  const limit = Math.min(to, from + 600);
  let paren = 0;
  let angle = 0;
  let bracket = 0;
  let end = limit;

  for (let i = from; i < limit; i += 1) {
    const ch = source[i] ?? "";
    if (ch === "(") {
      paren += 1;
      continue;
    }
    if (ch === ")") {
      if (paren > 0) paren -= 1;
      continue;
    }
    if (ch === "<") {
      angle += 1;
      continue;
    }
    if (ch === ">") {
      if (angle > 0) angle -= 1;
      continue;
    }
    if (ch === "[") {
      bracket += 1;
      continue;
    }
    if (ch === "]") {
      if (bracket > 0) bracket -= 1;
      continue;
    }
    if (paren === 0 && angle === 0 && bracket === 0) {
      if (ch === "{") {
        end = i;
        break;
      }
      if (ch === "=" && source[i + 1] === ">") {
        end = i;
        break;
      }
      if (stopAtEquals && ch === "=" && source[i + 1] !== ">" && source[i + 1] !== "=") {
        end = i;
        break;
      }
      if (ch === ";") {
        end = i;
        break;
      }
    }
  }

  const raw = source.slice(from, end);
  const firstNewline = raw.indexOf("\n");
  const singleLine = firstNewline >= 0 && !raw.includes("(") ? raw.slice(0, firstNewline) : raw;
  const normalized = collapseSpaces(singleLine);
  return normalized.length > MAX_SIGNATURE_CHARS
    ? normalized.slice(0, MAX_SIGNATURE_CHARS).trimEnd()
    : normalized;
}

function findChildByName(node: SyntaxNode, name: string): SyntaxNode | null {
  for (let child = node.firstChild; child !== null; child = child.nextSibling) {
    if (child.name === name) return child;
  }
  return null;
}

function collectClassMethods(
  classNode: SyntaxNode,
  source: string,
  lineStarts: readonly number[],
  out: AstSymbol[],
): void {
  const body = findChildByName(classNode, "ClassBody");
  if (!body) return;
  for (let child = body.firstChild; child !== null; child = child.nextSibling) {
    if (child.name !== "MethodDeclaration") continue;
    const prop = findChildByName(child, "PropertyDefinition");
    if (!prop) continue;
    const name = source.slice(prop.from, prop.to).trim();
    if (name.length === 0) continue;
    out.push({
      name,
      kind: "method",
      startLine: offsetToLine(lineStarts, child.from),
      endLine: offsetToLine(lineStarts, Math.max(child.from, child.to - 1)),
      exported: false,
      signature: extractHeaderSignature(source, child.from, child.to, false),
    });
  }
}

function collectDeclaration(
  decl: SyntaxNode,
  exported: boolean,
  headerFrom: number,
  source: string,
  lineStarts: readonly number[],
  out: AstSymbol[],
): void {
  const startLine = offsetToLine(lineStarts, headerFrom);
  const endLine = offsetToLine(lineStarts, Math.max(decl.from, decl.to - 1));

  if (decl.name === "FunctionDeclaration") {
    const id = findChildByName(decl, "VariableDefinition");
    if (!id) return;
    const name = source.slice(id.from, id.to).trim();
    if (name.length === 0) return;
    out.push({
      name,
      kind: "function",
      startLine,
      endLine,
      exported,
      signature: extractHeaderSignature(source, headerFrom, decl.to, false),
    });
    return;
  }

  if (decl.name === "ClassDeclaration") {
    const id = findChildByName(decl, "VariableDefinition");
    if (id) {
      const name = source.slice(id.from, id.to).trim();
      if (name.length > 0) {
        out.push({
          name,
          kind: "class",
          startLine,
          endLine,
          exported,
          signature: extractHeaderSignature(source, headerFrom, decl.to, false),
        });
      }
    }
    collectClassMethods(decl, source, lineStarts, out);
    return;
  }

  if (decl.name === "InterfaceDeclaration") {
    const id = findChildByName(decl, "TypeDefinition");
    if (!id) return;
    const name = source.slice(id.from, id.to).trim();
    if (name.length === 0) return;
    out.push({
      name,
      kind: "interface",
      startLine,
      endLine,
      exported,
      signature: extractHeaderSignature(source, headerFrom, decl.to, false),
    });
    return;
  }

  if (decl.name === "TypeAliasDeclaration") {
    const id = findChildByName(decl, "TypeDefinition");
    if (!id) return;
    const name = source.slice(id.from, id.to).trim();
    if (name.length === 0) return;
    out.push({
      name,
      kind: "type",
      startLine,
      endLine,
      exported,
      signature: extractHeaderSignature(source, headerFrom, decl.to, true),
    });
    return;
  }

  if (decl.name === "EnumDeclaration") {
    const id =
      findChildByName(decl, "TypeDefinition") ?? findChildByName(decl, "VariableDefinition");
    if (!id) return;
    const name = source.slice(id.from, id.to).trim();
    if (name.length === 0) return;
    out.push({
      name,
      kind: "type",
      startLine,
      endLine,
      exported,
      signature: extractHeaderSignature(source, headerFrom, decl.to, false),
    });
    return;
  }

  if (decl.name === "VariableDeclaration") {
    const id = findChildByName(decl, "VariableDefinition");
    if (!id) return;
    const name = source.slice(id.from, id.to).trim();
    if (name.length === 0) return;
    const isFn =
      findChildByName(decl, "ArrowFunction") !== null ||
      findChildByName(decl, "FunctionExpression") !== null;
    if (!isFn && !exported) return;
    out.push({
      name,
      kind: isFn ? "function" : "const",
      startLine,
      endLine,
      exported,
      signature: extractHeaderSignature(source, headerFrom, decl.to, !isFn),
    });
  }
}

/** Top-level declarations and class methods of a JS/TS source, with export flags and signatures. */
export function extractJsTsSymbols(source: string, filePath: string): AstSymbol[] {
  if (source.length === 0) return [];
  const tree = parserFor(filePath).parse(source);
  const lineStarts = buildLineStarts(source);
  const symbols: AstSymbol[] = [];

  for (let node = tree.topNode.firstChild; node !== null; node = node.nextSibling) {
    if (node.name === "ExportDeclaration") {
      for (let child = node.firstChild; child !== null; child = child.nextSibling) {
        if (DECLARATIONS.has(child.name)) {
          collectDeclaration(child, true, node.from, source, lineStarts, symbols);
        }
      }
      continue;
    }
    collectDeclaration(node, false, node.from, source, lineStarts, symbols);
  }

  return symbols;
}

export interface AstSyntaxError {
  readonly line: number;
  readonly column: number;
}

/** Parse error positions from the Lezer grammar: a syntax check for JS/TS without a language server. */
export function syntaxErrorsForJsTs(source: string, filePath: string): AstSyntaxError[] {
  const tree = parserFor(filePath).parse(source);
  const lineStarts = buildLineStarts(source);
  const errors: AstSyntaxError[] = [];
  tree.iterate({
    enter(node) {
      if (!node.type.isError || errors.length >= 20) return;
      const line = offsetToLine(lineStarts, node.from);
      errors.push({ line, column: node.from - (lineStarts[line - 1] ?? 0) + 1 });
    },
  });
  return errors;
}
