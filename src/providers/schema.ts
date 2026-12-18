import type { ModelConfig, StructuredOutputFormat } from "../config/schema";
import { isObject } from "../util/json";
import { flattenRootObject, jsonPointer } from "../util/schema-flatten";

export type Warn = (message: string) => void;

export const defaultWarn: Warn = (message) => {
  process.emitWarning(message, { code: "FLECTEN_PROVIDER_SCHEMA" });
};

interface StrictNode {
  ok: boolean;
  value?: unknown;
  reason?: string;
}

function allowsNull(schema: unknown): boolean {
  if (!isObject(schema)) return false;
  if (schema.type === "null") return true;
  if (Array.isArray(schema.type) && schema.type.includes("null")) return true;
  if (Array.isArray(schema.anyOf) && schema.anyOf.some((branch) => allowsNull(branch))) return true;
  if (Array.isArray(schema.oneOf) && schema.oneOf.some((branch) => allowsNull(branch))) return true;
  return false;
}

function makeNullable(schema: unknown): unknown {
  if (!isObject(schema) || allowsNull(schema)) return schema;
  if (typeof schema.type === "string" && !("enum" in schema) && !("const" in schema)) {
    return { ...schema, type: [schema.type, "null"] };
  }
  if (Array.isArray(schema.anyOf)) {
    return { ...schema, anyOf: [...schema.anyOf, { type: "null" }] };
  }
  return { anyOf: [schema, { type: "null" }] };
}

function strictNode(value: unknown): StrictNode {
  if (Array.isArray(value)) {
    const output: unknown[] = [];
    for (const entry of value) {
      const next = strictNode(entry);
      if (!next.ok) return next;
      output.push(next.value);
    }
    return { ok: true, value: output };
  }
  if (!isObject(value)) return { ok: true, value };

  if ("patternProperties" in value || "unevaluatedProperties" in value) {
    return { ok: false, reason: "pattern or unevaluated properties are not supported" };
  }
  if ("additionalProperties" in value && value.additionalProperties !== false) {
    return { ok: false, reason: "additionalProperties must be false" };
  }

  const output: Record<string, unknown> = { ...value };
  delete output.$schema;
  delete output.$id;
  delete output.$comment;
  delete output.format;
  if (Array.isArray(output.oneOf) && output.anyOf === undefined) {
    output.anyOf = output.oneOf;
    delete output.oneOf;
  }
  for (const key of ["allOf", "anyOf", "oneOf"] as const) {
    const branch = output[key];
    if (Array.isArray(branch)) {
      const next = strictNode(branch);
      if (!next.ok) return next;
      output[key] = next.value;
    }
  }
  for (const key of ["$defs", "definitions"] as const) {
    const definitions = value[key];
    if (isObject(definitions)) {
      const next: Record<string, unknown> = {};
      for (const [name, schema] of Object.entries(definitions)) {
        const transformed = strictNode(schema);
        if (!transformed.ok) return transformed;
        next[name] = transformed.value;
      }
      output[key] = next;
    }
  }
  if (value.items !== undefined) {
    const next = strictNode(value.items);
    if (!next.ok) return next;
    output.items = next.value;
  }
  if (Array.isArray(value.prefixItems)) {
    const next = strictNode(value.prefixItems);
    if (!next.ok) return next;
    output.prefixItems = next.value;
  }

  if (isObject(value.properties)) {
    const explicitRequired = Array.isArray(value.required)
      ? value.required.filter((entry): entry is string => typeof entry === "string")
      : [];
    const requiredSet = new Set(explicitRequired);
    const properties: Record<string, unknown> = {};
    for (const [name, schema] of Object.entries(value.properties)) {
      const transformed = strictNode(schema);
      if (!transformed.ok) return transformed;
      properties[name] = !requiredSet.has(name)
        ? makeNullable(transformed.value)
        : transformed.value;
    }
    output.type = "object";
    output.properties = properties;
    output.required = [...new Set([...explicitRequired, ...Object.keys(properties)])];
    output.additionalProperties = false;
  } else if (value.type === "object") {
    output.properties = {};
    output.required = [];
    output.additionalProperties = false;
  }

  return { ok: true, value: output };
}

export interface StrictSchemaResult {
  schema: Record<string, unknown>;
  strict: boolean;
  reason?: string;
}

const strictMemo = new WeakMap<Record<string, unknown>, StrictSchemaResult>();
const openaiMemo = new WeakMap<Record<string, unknown>, Record<string, unknown>>();
const anthropicMemo = new WeakMap<Record<string, unknown>, Record<string, unknown>>();

export function strictSchema(parameters: Record<string, unknown>): StrictSchemaResult {
  const hit = strictMemo.get(parameters);
  if (hit) return hit;
  const flattened = flattenRootObject(parameters, parameters);
  const result = strictNode(flattened);
  if (!result.ok) {
    const fallback: StrictSchemaResult = {
      schema: parameters,
      strict: false,
      ...(result.reason === undefined ? {} : { reason: result.reason }),
    };
    strictMemo.set(parameters, fallback);
    return fallback;
  }
  const schema = result.value as Record<string, unknown>;
  if (schema.type !== "object" && !isObject(schema.properties)) {
    const fallback: StrictSchemaResult = {
      schema: parameters,
      strict: false,
      reason: "the root schema must be an object",
    };
    strictMemo.set(parameters, fallback);
    return fallback;
  }
  const computed: StrictSchemaResult = { schema, strict: true };
  strictMemo.set(parameters, computed);
  return computed;
}

export function structuredOutputFormat(
  model: ModelConfig | undefined,
): StructuredOutputFormat | undefined {
  const value = model?.structuredOutput;
  return value !== undefined && typeof value === "object" ? value : undefined;
}

export function jsonSchemaFormat(
  format: StructuredOutputFormat,
  warn: Warn,
): { schema: Record<string, unknown>; strict: boolean } {
  if (!format.strict) return { schema: format.schema, strict: false };
  const transformed = strictSchema(format.schema);
  if (transformed.strict) return { schema: transformed.schema, strict: true };
  warn(`structured output for "${format.name}" is not strict-compatible: ${transformed.reason}`);
  return { schema: format.schema, strict: false };
}

function clone(value: unknown, root: unknown, seen: Set<string>): unknown {
  if (Array.isArray(value)) return value.map((entry) => clone(entry, root, seen));
  if (!isObject(value)) return value;
  let output: Record<string, unknown> = {};
  if (typeof value.$ref === "string" && !seen.has(value.$ref)) {
    const target = jsonPointer(value.$ref, root);
    if (isObject(target)) {
      const resolved = clone(target, root, new Set([...seen, value.$ref]));
      if (isObject(resolved)) output = resolved;
    }
  }
  for (const [key, entry] of Object.entries(value)) {
    if (key === "$ref" || key === "$defs" || key === "definitions") continue;
    if (key === "$schema" || key === "$id" || key === "$comment") continue;
    output[key] = clone(entry, root, seen);
  }
  return output;
}

export function anthropicSchema(schema: Record<string, unknown>): Record<string, unknown> {
  const hit = anthropicMemo.get(schema);
  if (hit) return hit;
  const cloned = clone(schema, schema, new Set());
  const output = isObject(cloned) ? flattenRootObject(cloned, cloned) : {};
  if (output.type === undefined && isObject(output.properties)) output.type = "object";
  anthropicMemo.set(schema, output);
  return output;
}

function stripFormatNode(value: unknown): unknown {
  if (Array.isArray(value)) return value.map((entry) => stripFormatNode(entry));
  if (!isObject(value)) return value;
  const output: Record<string, unknown> = {};
  for (const [key, entry] of Object.entries(value)) {
    if (key === "format") continue;
    output[key] = stripFormatNode(entry);
  }
  return output;
}

export function openaiSchema(schema: Record<string, unknown>): Record<string, unknown> {
  const hit = openaiMemo.get(schema);
  if (hit) return hit;
  const cloned = stripFormatNode(clone(schema, schema, new Set()));
  const output = isObject(cloned) ? flattenRootObject(cloned, cloned) : {};
  if (output.type === undefined && isObject(output.properties)) output.type = "object";
  openaiMemo.set(schema, output);
  return output;
}

const GEMINI_DROP = new Set([
  "additionalProperties",
  "patternProperties",
  "unevaluatedProperties",
  "propertyNames",
  "not",
  "if",
  "then",
  "else",
  "dependentSchemas",
  "dependentRequired",
  "dependencies",
  "contains",
  "minContains",
  "maxContains",
  "uniqueItems",
  "exclusiveMinimum",
  "exclusiveMaximum",
  "multipleOf",
  "examples",
  "prefixItems",
  "readOnly",
  "writeOnly",
  "deprecated",
  "minProperties",
  "maxProperties",
  "contentMediaType",
  "contentEncoding",
]);

const GEMINI_STRING_FORMATS = new Set(["enum", "date-time"]);
const GEMINI_NUMBER_FORMATS = new Set(["int32", "int64", "float", "double"]);

function mergeAllOf(branches: unknown[]): Record<string, unknown> {
  const output: Record<string, unknown> = {};
  for (const branch of branches) {
    if (!isObject(branch)) continue;
    for (const [key, value] of Object.entries(branch)) {
      if (key === "properties" && isObject(value)) {
        output.properties = {
          ...(isObject(output.properties) ? output.properties : {}),
          ...value,
        };
      } else if (key === "required" && Array.isArray(value)) {
        const existing = Array.isArray(output.required) ? output.required : [];
        const next = value.filter((entry): entry is string => typeof entry === "string");
        output.required = [...new Set([...existing, ...next])];
      } else {
        output[key] = value;
      }
    }
  }
  return output;
}

function isGeminiFormatSupported(type: unknown, format: unknown): boolean {
  if (typeof format !== "string") return false;
  if (type === "string") return GEMINI_STRING_FORMATS.has(format);
  if (type === "number" || type === "integer") return GEMINI_NUMBER_FORMATS.has(format);
  return false;
}

function geminiNode(value: unknown): unknown {
  if (Array.isArray(value)) return value.map((entry) => geminiNode(entry));
  if (!isObject(value)) return value;

  const output: Record<string, unknown> = {};
  for (const [key, entry] of Object.entries(value)) {
    if (GEMINI_DROP.has(key)) continue;
    if (key === "properties" && isObject(entry)) {
      const properties: Record<string, unknown> = {};
      for (const [name, schema] of Object.entries(entry)) {
        properties[name] = geminiNode(schema);
      }
      output.properties = properties;
    } else if (key === "items" || key === "anyOf" || key === "oneOf" || key === "allOf") {
      output[key] = Array.isArray(entry)
        ? entry.map((schema) => geminiNode(schema))
        : geminiNode(entry);
    } else {
      output[key] = geminiNode(entry);
    }
  }

  if (Array.isArray(output.allOf)) {
    const merged = mergeAllOf(output.allOf);
    delete output.allOf;
    for (const [key, entry] of Object.entries(merged)) output[key] = entry;
  }
  if (Array.isArray(output.oneOf)) {
    output.anyOf = output.oneOf;
    delete output.oneOf;
  }
  if ("const" in output) {
    if (output.enum === undefined && typeof output.const === "string") {
      output.enum = [output.const];
      output.type ??= "string";
    }
    delete output.const;
  }
  if (Array.isArray(output.type)) {
    const types = output.type.filter((entry): entry is string => typeof entry === "string");
    const hasNull = types.includes("null");
    const nonNull = types.filter((entry) => entry !== "null");
    if (nonNull.length === 1) {
      output.type = nonNull[0];
      if (hasNull) output.nullable = true;
    } else if (nonNull.length > 1) {
      delete output.type;
      delete output.nullable;
      output.anyOf = nonNull.map((entry) => ({
        type: entry,
        ...(hasNull ? { nullable: true } : {}),
      }));
    } else {
      delete output.type;
    }
  }
  if (Array.isArray(output.anyOf)) {
    const hadNull = output.anyOf.some((entry) => isObject(entry) && entry.type === "null");
    const nonNull = output.anyOf.filter((entry) => !(isObject(entry) && entry.type === "null"));
    const wantsNull = hadNull || output.nullable === true;
    delete output.nullable;
    if (nonNull.length === 1 && isObject(nonNull[0])) {
      const description = typeof output.description === "string" ? output.description : undefined;
      delete output.anyOf;
      Object.assign(output, nonNull[0]);
      if (description && output.description === undefined) output.description = description;
      if (wantsNull && !Array.isArray(output.anyOf)) output.nullable = true;
    } else if (nonNull.length > 1) {
      output.anyOf = wantsNull
        ? nonNull.map((entry) =>
            isObject(entry) && !Array.isArray(entry.anyOf) ? { ...entry, nullable: true } : entry,
          )
        : nonNull;
    } else {
      delete output.anyOf;
    }
  }
  if (output.type === "null") {
    output.type = "string";
    output.nullable = true;
  }
  if (output.type === undefined && isObject(output.properties)) {
    output.type = "object";
  }
  if (Array.isArray(output.enum)) {
    if (output.type !== undefined && output.type !== "string") {
      delete output.enum;
    } else {
      const hasNull = output.enum.some((entry) => entry === null);
      const strings = [
        ...new Set(
          output.enum
            .filter((entry) => entry !== null && entry !== undefined)
            .map((entry) => String(entry)),
        ),
      ];
      if (hasNull && !Array.isArray(output.anyOf)) output.nullable = true;
      if (strings.length > 0) {
        output.enum = strings;
        output.type = "string";
      } else {
        delete output.enum;
      }
    }
  }
  if (output.type === "array" && !isObject(output.items)) {
    output.items =
      Array.isArray(output.items) && isObject(output.items[0])
        ? output.items[0]
        : { type: "string" };
  }
  if ("format" in output && !isGeminiFormatSupported(output.type, output.format)) {
    delete output.format;
  }
  return output;
}

export function geminiSchema(schema: Record<string, unknown>): Record<string, unknown> {
  const cloned = clone(schema, schema, new Set());
  const flattened = isObject(cloned) ? flattenRootObject(cloned, cloned) : {};
  const transformed = geminiNode(flattened);
  if (!isObject(transformed)) return {};
  const result = Array.isArray(transformed.anyOf)
    ? flattenRootObject(transformed, transformed)
    : transformed;
  if (result.type === undefined && isObject(result.properties)) result.type = "object";
  return result;
}
