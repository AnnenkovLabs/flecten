import { z } from "zod";
import { isObject } from "../../util/json";

export const askOptionSchema = z
  .object({
    label: z
      .string()
      .trim()
      .min(1)
      .max(160)
      .describe(
        "Short choice label (1-5 words); append ' (Recommended)' on a recommended first choice",
      ),
    description: z.string().trim().max(400).optional().describe("Brief explanation of this option"),
  })
  .strict();

export const askQuestionSchema = z
  .object({
    id: z.string().trim().min(1).max(64).optional().describe("Optional stable question identifier"),
    header: z.string().trim().min(1).max(40).describe("Short label for this question (1-3 words)"),
    question: z.string().trim().min(1).max(1000).describe("Complete question shown to the user"),
    options: z
      .array(askOptionSchema)
      .max(10)
      .default([])
      .describe(
        "Selectable choices (2-4 ideal), or empty for free-form text. Do not include an 'Other' option; the UI adds one automatically when allowCustom is not false.",
      ),
    multiple: z.boolean().optional().describe("Allow selecting multiple choices"),
    allowCustom: z.boolean().optional().describe("Allow typing a custom answer (default true)"),
  })
  .strict();

export const askParametersSchema = z
  .object({
    questions: z
      .array(askQuestionSchema)
      .min(1)
      .max(6)
      .describe("One to six focused questions for the user"),
    background: z
      .boolean()
      .optional()
      .describe(
        "When true, post the question without blocking so you can continue independent work; the user's answer arrives asynchronously as a follow-up message.",
      ),
  })
  .strict();

function normalizeOption(option: unknown): unknown {
  if (typeof option === "string") {
    const trimmed = option.trim();
    return trimmed.length > 0 ? { label: trimmed } : option;
  }
  return option;
}

function fallbackHeader(question: unknown, index: number): string {
  if (typeof question !== "string") return `Question ${index + 1}`;
  const first = question.trim().split("\n")[0] ?? "";
  const clipped = first.length > 30 ? `${first.slice(0, 27).trimEnd()}...` : first;
  return clipped || `Question ${index + 1}`;
}

function normalizeQuestion(entry: unknown, index: number): unknown {
  if (!isObject(entry)) return entry;
  const options = Array.isArray(entry.options) ? entry.options.map(normalizeOption) : [];
  const header =
    typeof entry.header === "string" && entry.header.trim().length > 0
      ? entry.header.trim().slice(0, 40)
      : fallbackHeader(entry.question, index);
  const multiple =
    typeof entry.multiple === "boolean"
      ? entry.multiple
      : typeof entry.isMultiSelect === "boolean"
        ? entry.isMultiSelect
        : undefined;
  const allowCustom =
    typeof entry.allowCustom === "boolean"
      ? entry.allowCustom
      : typeof entry.isOther === "boolean"
        ? entry.isOther
        : undefined;
  return {
    ...(typeof entry.id === "string" && entry.id.trim().length > 0 ? { id: entry.id.trim() } : {}),
    header,
    question: entry.question,
    options,
    ...(multiple === undefined ? {} : { multiple }),
    ...(allowCustom === undefined ? {} : { allowCustom }),
  };
}

/** Accepts `{ questions: [...] }` as well as legacy single-question `{ question, options }` calls. */
const askRuntimeSchema = z.preprocess((raw) => {
  if (!isObject(raw)) return raw;
  const background =
    typeof raw.background === "boolean"
      ? raw.background
      : typeof raw.nonBlocking === "boolean"
        ? raw.nonBlocking
        : typeof raw.async === "boolean"
          ? raw.async
          : undefined;
  const extra = background === undefined ? {} : { background };
  if (Array.isArray(raw.questions)) {
    return { questions: raw.questions.map(normalizeQuestion), ...extra };
  }
  if (typeof raw.question === "string") {
    return { questions: [normalizeQuestion(raw, 0)], ...extra };
  }
  return raw;
}, askParametersSchema);

export const askSpec = {
  name: "ask",
  description:
    "Ask the user 1-6 clarifying questions when missing information materially changes the work. By default this pauses until the user replies; set background: true to ask without blocking and continue independent work while the user answers whenever convenient (their reply arrives asynchronously as a follow-up message). Prefer sensible defaults for reversible choices. Put any recommended choice first with ' (Recommended)' at the end of its label. A custom-answer input is added automatically unless allowCustom is false.",
  schema: askRuntimeSchema,
  parametersSchema: askParametersSchema,
};

export type AskArgs = z.infer<typeof askParametersSchema>;
export type AskOption = z.infer<typeof askOptionSchema>;
export type AskQuestion = z.infer<typeof askQuestionSchema>;
