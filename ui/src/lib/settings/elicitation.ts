import { z } from "zod";
import { t } from "../i18n.svelte";
import type { ElicitationRequest, ElicitationValue } from "./extension-types";

export interface ElicitationField {
  name: string;
  label: string;
  description?: string | undefined;
  required: boolean;
  type: "string" | "number" | "integer" | "boolean" | "choice" | "choices" | "unsupported";
  format?: "email" | "uri" | "date" | "date-time" | undefined;
  choices?: { value: string; label: string }[] | undefined;
  default?: ElicitationValue | undefined;
  minimum?: number | undefined;
  maximum?: number | undefined;
  minLength?: number | undefined;
  maxLength?: number | undefined;
  minItems?: number | undefined;
  maxItems?: number | undefined;
}

const Titled = z.object({ const: z.string(), title: z.string().optional() });
const limit = z.number().optional();
const Property = z.object({
  type: z.enum(["string", "number", "integer", "boolean", "array"]),
  title: z.string().optional(),
  description: z.string().optional(),
  format: z.enum(["email", "uri", "date", "date-time"]).optional().catch(undefined),
  enum: z.array(z.string()).optional(),
  enumNames: z.array(z.string()).optional(),
  oneOf: z.array(Titled).optional(),
  items: z
    .object({ enum: z.array(z.string()).optional(), anyOf: z.array(Titled).optional() })
    .optional(),
  default: z
    .union([z.string(), z.number(), z.boolean(), z.array(z.string())])
    .optional()
    .catch(undefined),
  minimum: limit,
  maximum: limit,
  minLength: limit,
  maxLength: limit,
  minItems: limit,
  maxItems: limit,
});

const titled = (list: z.infer<typeof Titled>[]) =>
  list.map((entry) => ({ value: entry.const, label: entry.title ?? entry.const }));
const plain = (list: string[], names: string[] = []) =>
  list.map((value, index) => ({ value, label: names[index] ?? value }));

export function elicitationFields(request: ElicitationRequest): ElicitationField[] {
  return Object.entries(request.requestedSchema?.properties ?? {}).map(([name, raw]) => {
    const required = request.requestedSchema?.required?.includes(name) === true;
    const parsed = Property.safeParse(raw);
    if (!parsed.success) return { name, label: name, required, type: "unsupported" };
    const { type, title, enum: values, enumNames, oneOf, items, ...rest } = parsed.data;
    const field = { ...rest, name, label: title ?? name, required };
    if (type === "array") {
      const choices = items?.anyOf ? titled(items.anyOf) : items?.enum && plain(items.enum);
      return { ...field, type: choices ? "choices" : "unsupported", choices };
    }
    const choices = oneOf ? titled(oneOf) : values && plain(values, enumNames);
    return type === "string" && choices
      ? { ...field, type: "choice", choices }
      : { ...field, type };
  });
}

// Format checks of values a person typed, before they leave for the server.
const EMAIL = /^[^\s@]+@[^\s@]+$/;
const DATE = /^\d{4}-\d{2}-\d{2}$/;

function checkText(field: ElicitationField, value: string): string | undefined {
  const { minLength, maxLength, format, label } = field;
  if (
    (minLength !== undefined && value.length < minLength) ||
    (maxLength !== undefined && value.length > maxLength)
  )
    return t("Check the length of “{0}”.", [label]);
  if (format === "email" && !EMAIL.test(value)) return t("Enter an email address");
  if (format === "uri" && !URL.canParse(value)) return t("Enter a full web address");
  if (format === "date" && !DATE.test(value)) return t("Enter a date");
  if (format === "date-time" && Number.isNaN(Date.parse(value))) return t("Enter a date");
  return undefined;
}

function check(field: ElicitationField, value: ElicitationValue): string | undefined {
  const { type, label } = field;
  const known = (item: string) => field.choices?.some((choice) => choice.value === item) === true;
  if (type === "unsupported")
    return t("The “{0}” field uses an unsupported schema. Reject the request.", [label]);
  if (type === "number" || type === "integer") {
    if (
      typeof value !== "number" ||
      !Number.isFinite(value) ||
      (type === "integer" && !Number.isInteger(value))
    )
      return t("Enter a number in “{0}”.", [label]);
    const outside =
      (field.minimum !== undefined && value < field.minimum) ||
      (field.maximum !== undefined && value > field.maximum);
    return outside ? t("The number in “{0}” is outside the allowed range.", [label]) : undefined;
  }
  if (type === "choices") {
    if (!Array.isArray(value) || !value.every(known))
      return t("Select a value for “{0}”.", [label]);
    if (field.minItems !== undefined && value.length < field.minItems)
      return t("Choose at least {0}", [field.minItems]);
    if (field.maxItems !== undefined && value.length > field.maxItems)
      return t("Choose at most {0}", [field.maxItems]);
    return undefined;
  }
  if (typeof value !== "string") return undefined;
  if (type === "choice") return known(value) ? undefined : t("Select a value for “{0}”.", [label]);
  return checkText(field, value);
}

/** The reply to send, or a message for each field that has to change. */
export function elicitationContent(
  fields: ElicitationField[],
  values: Record<string, ElicitationValue>,
): { content: Record<string, ElicitationValue> } | { error: Record<string, string> } {
  const content: Record<string, ElicitationValue> = {};
  const error: Record<string, string> = {};
  for (const field of fields) {
    const value = values[field.name];
    if (value === undefined || value === "" || (Array.isArray(value) && value.length === 0)) {
      if (!field.required) continue;
      if (field.type === "boolean") content[field.name] = false;
      else error[field.name] = t("Fill in “{0}”.", [field.label]);
      continue;
    }
    const problem = check(field, value);
    if (problem) error[field.name] = problem;
    else if (field.format === "date-time" && typeof value === "string")
      content[field.name] = new Date(value).toISOString();
    else content[field.name] = value;
  }
  return Object.keys(error).length > 0 ? { error } : { content };
}

/** The defaults of the schema, in the form the inputs take. */
export function elicitationDefaults(fields: ElicitationField[]): Record<string, ElicitationValue> {
  const values: Record<string, ElicitationValue> = {};
  for (const field of fields) {
    const value = field.default;
    if (value === undefined) continue;
    if (
      field.format === "date-time" &&
      typeof value === "string" &&
      !Number.isNaN(Date.parse(value))
    ) {
      const date = new Date(value);
      // The input takes local time without a zone.
      values[field.name] = new Date(date.getTime() - date.getTimezoneOffset() * 60_000)
        .toISOString()
        .slice(0, 16);
    } else values[field.name] = value;
  }
  return values;
}
