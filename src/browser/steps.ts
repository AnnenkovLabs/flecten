import { z } from "zod";
import { HANDOFF_KINDS } from "../../shared/browser";

/** One step of `browser_act`: flat, so that every provider reads the same schema. */
export const STEPS = [
  "click",
  "fill",
  "type",
  "press",
  "select",
  "check",
  "hover",
  "drag",
  "scroll",
  "upload",
  "wait",
  "dialog",
  "point",
  "handoff",
] as const;

export const StepFieldsSchema = z
  .object({
    do: z.enum(STEPS).describe("What to do."),
    ref: z.string().max(32).optional().describe("Element from browser_look, such as e12."),
    text: z
      .string()
      .max(100_000)
      .optional()
      .describe("fill, type: the text. wait: text to appear. handoff: what the person should do."),
    key: z.string().max(64).optional().describe("press: a key name such as Enter or Control+a."),
    options: z.array(z.string()).max(100).optional().describe("select: option labels or values."),
    on: z.boolean().optional().describe("check: the wanted state, true by default."),
    to: z.string().max(32).optional().describe("drag: ref to drop on."),
    button: z.enum(["left", "right", "middle"]).optional().describe("click: mouse button."),
    double: z.boolean().optional().describe("click: double click."),
    keys: z
      .array(z.enum(["Alt", "Control", "Meta", "Shift"]))
      .optional()
      .describe("click: keys held down."),
    by: z.number().int().optional().describe("scroll: pixels down, negative is up."),
    paths: z.array(z.string().min(1)).min(1).max(20).optional().describe("upload: file paths."),
    gone: z.string().max(500).optional().describe("wait: text to disappear."),
    url: z.string().max(2000).optional().describe("wait: text the address must contain."),
    ms: z.number().int().min(1).max(30_000).optional().describe("wait: milliseconds."),
    x: z.number().optional().describe("point: pixels from the left of the page."),
    y: z.number().optional().describe("point: pixels from the top of the page."),
    accept: z.boolean().optional().describe("dialog: accept it, or dismiss with false."),
    ask: z.enum(HANDOFF_KINDS).optional().describe("handoff: the kind of job for the person."),
  })
  .strict();
export type Step = z.infer<typeof StepFieldsSchema>;

const NEEDS: Partial<Record<Step["do"], readonly (keyof Step)[]>> = {
  click: ["ref"],
  fill: ["ref", "text"],
  type: ["text"],
  press: ["key"],
  select: ["ref", "options"],
  check: ["ref"],
  hover: ["ref"],
  drag: ["ref", "to"],
  upload: ["ref", "paths"],
  point: ["x", "y"],
  handoff: ["ask", "text"],
};

export const StepSchema = StepFieldsSchema.superRefine((step, context) => {
  if (step.do === "handoff" && (step.text?.length ?? 0) > 300)
    context.addIssue({
      code: "custom",
      message: "handoff takes a text of at most 300 characters.",
    });
  const missing = (NEEDS[step.do] ?? []).filter((field) => step[field] === undefined);
  if (missing.length)
    context.addIssue({ code: "custom", message: `${step.do} needs ${missing.join(" and ")}.` });
  if (step.do === "wait" && !step.text && !step.gone && !step.url && !step.ms)
    context.addIssue({ code: "custom", message: "wait needs text, gone, url or ms." });
});
