// Tool schemas within the JSON Schema subset that Claude accepts for strict tool use.
// https://platform.claude.com/docs/en/build-with-claude/structured-outputs#json-schema-limitations
import { isObject } from "../util/json";
import { anthropicSchema } from "./schema";

const COPIED = ["type", "title", "enum", "const", "default"] as const;
/** Constraints outside the subset. They move to the description; the caller still validates them. */
const DESCRIBED = [
  "minimum",
  "maximum",
  "exclusiveMinimum",
  "exclusiveMaximum",
  "multipleOf",
  "minLength",
  "maxLength",
  "pattern",
  "minItems",
  "maxItems",
  "uniqueItems",
] as const;
const FORMATS = new Set([
  "date-time",
  "time",
  "date",
  "duration",
  "email",
  "hostname",
  "uri",
  "ipv4",
  "ipv6",
  "uuid",
]);
/** Keywords that change the accepted shape, so dropping them would mislead the model. */
const UNSUPPORTED = [
  "$ref",
  "allOf",
  "not",
  "if",
  "prefixItems",
  "patternProperties",
  "propertyNames",
  "unevaluatedProperties",
] as const;
const MAX_OPTIONAL = 24;
const MAX_UNIONS = 16;

interface Usage {
  optional: number;
  unions: number;
}

function describe(schema: Record<string, unknown>): string | undefined {
  const limits = DESCRIBED.filter(
    (key) =>
      schema[key] !== undefined &&
      !(key === "minItems" && (schema[key] === 0 || schema[key] === 1)) &&
      // The implicit safe integer range says nothing about the field.
      Math.abs(Number(schema[key])) !== Number.MAX_SAFE_INTEGER,
  ).map((key) => `${key} ${String(schema[key])}`);
  const text = typeof schema.description === "string" ? schema.description : "";
  const note = limits.length > 0 ? `Constraints: ${limits.join(", ")}.` : "";
  return [text, note].filter(Boolean).join(" ") || undefined;
}

function strictObject(
  schema: Record<string, unknown>,
  usage: Usage,
): Record<string, unknown> | undefined {
  const { additionalProperties } = schema;
  if (additionalProperties !== undefined && additionalProperties !== false) return undefined;
  const entries = isObject(schema.properties) ? Object.entries(schema.properties) : [];
  const required = Array.isArray(schema.required) ? schema.required : [];
  const properties: Record<string, unknown> = {};
  for (const [name, value] of entries) {
    const child = strictNode(value, usage);
    if (!child) return undefined;
    if (!required.includes(name)) usage.optional += 1;
    properties[name] = child;
  }
  return { properties, required, additionalProperties: false };
}

function strictNode(schema: unknown, usage: Usage): Record<string, unknown> | undefined {
  if (!isObject(schema) || UNSUPPORTED.some((key) => key in schema)) return undefined;
  const description = describe(schema);
  const branches = schema.anyOf ?? schema.oneOf;
  if (branches !== undefined) {
    if (!Array.isArray(branches) || schema.type !== undefined || schema.properties !== undefined)
      return undefined;
    usage.unions += 1;
    const anyOf: Record<string, unknown>[] = [];
    for (const branch of branches) {
      const child = strictNode(branch, usage);
      if (!child) return undefined;
      anyOf.push(child);
    }
    return { anyOf, ...(description ? { description } : {}) };
  }
  if (schema.type === undefined && schema.enum === undefined && schema.const === undefined)
    return undefined;
  if (Array.isArray(schema.type)) usage.unions += 1;
  const output: Record<string, unknown> = {};
  for (const key of COPIED) if (schema[key] !== undefined) output[key] = schema[key];
  if (description) output.description = description;
  if (typeof schema.format === "string" && FORMATS.has(schema.format))
    output.format = schema.format;
  if (schema.minItems === 0 || schema.minItems === 1) output.minItems = schema.minItems;
  const types = Array.isArray(schema.type) ? schema.type : [schema.type];
  if (types.includes("array")) {
    const items = strictNode(schema.items, usage);
    if (!items) return undefined;
    output.items = items;
  }
  if (types.includes("object")) {
    const object = strictObject(schema, usage);
    if (!object) return undefined;
    Object.assign(output, object);
  }
  return output;
}

/** The strict form of a tool schema, or undefined when Claude cannot enforce its shape. */
export function claudeStrictSchema(
  parameters: Record<string, unknown>,
): Record<string, unknown> | undefined {
  const usage: Usage = { optional: 0, unions: 0 };
  const output = strictNode(anthropicSchema(parameters), usage);
  return output?.type === "object" && usage.optional <= MAX_OPTIONAL && usage.unions <= MAX_UNIONS
    ? output
    : undefined;
}
