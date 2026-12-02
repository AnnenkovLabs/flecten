import { isObject } from "../util/json";

export function jsonPointer(value: string, root: unknown): unknown {
  if (!value.startsWith("#/")) return undefined;
  let current: unknown = root;
  for (const raw of value.slice(2).split("/")) {
    const key = raw.split("~1").join("/").split("~0").join("~");
    if (!isObject(current)) return undefined;
    current = current[key];
  }
  return current;
}

function resolveRef(
  node: Record<string, unknown>,
  root: unknown,
  seen: Set<string>,
): Record<string, unknown> {
  if (typeof node.$ref !== "string" || seen.has(node.$ref)) return node;
  const target = jsonPointer(node.$ref, root);
  if (!isObject(target)) return node;
  const resolved = resolveRef(target, root, new Set([...seen, node.$ref]));
  const merged: Record<string, unknown> = { ...resolved };
  for (const [key, value] of Object.entries(node)) {
    if (key !== "$ref") merged[key] = value;
  }
  return merged;
}

function isNullSchema(value: unknown): boolean {
  return isObject(value) && value.type === "null";
}

function isObjectVariant(value: Record<string, unknown>): boolean {
  return value.type === "object" || isObject(value.properties);
}

function mergeTwoObjects(
  base: Record<string, unknown>,
  next: Record<string, unknown>,
): Record<string, unknown> {
  const output: Record<string, unknown> = { ...base };
  for (const [key, value] of Object.entries(next)) {
    if (key === "properties" && isObject(value)) {
      output.properties = {
        ...(isObject(output.properties) ? output.properties : {}),
        ...value,
      };
    } else if (key === "required" && Array.isArray(value)) {
      const prev = Array.isArray(output.required)
        ? output.required.filter((e): e is string => typeof e === "string")
        : [];
      const incoming = value.filter((e): e is string => typeof e === "string");
      output.required = [...new Set([...prev, ...incoming])];
    } else if (key === "additionalProperties" && output.additionalProperties !== undefined) {
      if (output.additionalProperties !== false || value !== false) {
        output.additionalProperties =
          output.additionalProperties !== false ? output.additionalProperties : value;
      }
    } else {
      output[key] = value;
    }
  }
  return output;
}

function expandObjectVariants(
  raw: unknown,
  root: unknown,
  seen: Set<string>,
): Record<string, unknown>[] | undefined {
  if (!isObject(raw)) return undefined;
  const node = resolveRef(raw, root, seen);
  const { allOf, anyOf, oneOf, ...rest } = node;

  let variants: Record<string, unknown>[] = [rest];

  if (Array.isArray(allOf) && allOf.length > 0) {
    for (const branch of allOf) {
      const expanded = expandObjectVariants(branch, root, seen);
      if (!expanded) return undefined;
      const next: Record<string, unknown>[] = [];
      for (const left of variants) {
        for (const right of expanded) next.push(mergeTwoObjects(left, right));
      }
      variants = next;
    }
  }

  const union = Array.isArray(anyOf) ? anyOf : Array.isArray(oneOf) ? oneOf : undefined;
  if (union && union.length > 0) {
    const collected: Record<string, unknown>[] = [];
    for (const branch of union) {
      if (isNullSchema(branch)) continue;
      const expanded = expandObjectVariants(branch, root, seen);
      if (!expanded) return undefined;
      for (const left of variants) {
        for (const right of expanded) collected.push(mergeTwoObjects(left, right));
      }
    }
    if (collected.length === 0) return undefined;
    variants = collected;
  }

  if (!variants.every(isObjectVariant)) return undefined;
  return variants;
}

function stringLiteralValues(schema: unknown): string[] | undefined {
  if (!isObject(schema)) return undefined;
  if (typeof schema.const === "string") return [schema.const];
  if (
    Array.isArray(schema.enum) &&
    schema.enum.length > 0 &&
    schema.enum.every((entry): entry is string => typeof entry === "string")
  ) {
    return schema.enum;
  }
  return undefined;
}

function mergePropertySchemas(schemas: unknown[]): unknown {
  const unique: unknown[] = [];
  const seen = new Set<string>();
  for (const schema of schemas) {
    const key = JSON.stringify(schema);
    if (seen.has(key)) continue;
    seen.add(key);
    unique.push(schema);
  }
  if (unique.length === 1) return unique[0];
  const literalLists = unique.map(stringLiteralValues);
  if (literalLists.every((list): list is string[] => list !== undefined)) {
    const description = unique
      .map((entry) =>
        isObject(entry) && typeof entry.description === "string" ? entry.description : undefined,
      )
      .find((entry) => entry !== undefined);
    return {
      type: "string",
      enum: [...new Set(literalLists.flat())],
      ...(description ? { description } : {}),
    };
  }
  return { anyOf: unique };
}

/**
 * Flattens top-level `anyOf`/`oneOf`/`allOf` object variants into a single `{ type: "object" }`
 * schema so Anthropic, OpenAI, and Gemini accept discriminated-union tool schemas.
 */
export function flattenRootObject(
  schema: Record<string, unknown>,
  root: unknown = schema,
): Record<string, unknown> {
  if (
    !Array.isArray(schema.anyOf) &&
    !Array.isArray(schema.oneOf) &&
    !Array.isArray(schema.allOf)
  ) {
    return schema;
  }
  const variants = expandObjectVariants(schema, root, new Set());
  if (!variants || variants.length === 0) return schema;

  const propBuckets = new Map<string, unknown[]>();
  const requiredSets: Set<string>[] = [];
  let unsupportedAdditional: unknown;
  let hasPatternProps = false;
  let hasUnevaluatedProps = false;

  for (const variant of variants) {
    if ("patternProperties" in variant) hasPatternProps = true;
    if ("unevaluatedProperties" in variant) hasUnevaluatedProps = true;
    if ("additionalProperties" in variant && variant.additionalProperties !== false) {
      unsupportedAdditional = variant.additionalProperties;
    }
    if (isObject(variant.properties)) {
      for (const [name, propSchema] of Object.entries(variant.properties)) {
        const bucket = propBuckets.get(name) ?? [];
        bucket.push(propSchema);
        propBuckets.set(name, bucket);
      }
    }
    const req = Array.isArray(variant.required)
      ? variant.required.filter((entry): entry is string => typeof entry === "string")
      : [];
    requiredSets.push(new Set(req));
  }

  const properties: Record<string, unknown> = {};
  for (const [name, bucket] of propBuckets) {
    properties[name] = mergePropertySchemas(bucket);
  }

  const firstReq = requiredSets[0] ?? new Set<string>();
  const required = [...firstReq].filter((name) => requiredSets.every((set) => set.has(name)));

  const { anyOf: _a, oneOf: _o, allOf: _all, ...rest } = schema;
  const output: Record<string, unknown> = {
    ...rest,
    type: "object",
    properties,
    ...(required.length > 0 ? { required } : {}),
  };
  if (required.length === 0) delete output.required;
  if (unsupportedAdditional !== undefined) output.additionalProperties = unsupportedAdditional;
  if (hasPatternProps) output.patternProperties = {};
  if (hasUnevaluatedProps) output.unevaluatedProperties = true;
  return output;
}
