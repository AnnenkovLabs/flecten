import { z } from "zod";

export const terminalParametersSchema = z
  .object({
    op: z.enum(["run", "write", "read", "kill", "list"]).describe("Operation"),
    id: z.string().min(1).optional().describe("Terminal tab id, default 'default'"),
    title: z.string().min(1).max(80).optional().describe("Optional tab label"),
    verification: z
      .boolean()
      .optional()
      .describe("Set true for a foreground run that verifies the task (tests, build or checks)."),
    command: z.string().optional().describe("run: shell command to execute"),
    input: z.string().optional().describe("write: raw stdin; include newline to submit"),
    cwd: z.string().optional().describe("Working directory when creating a terminal"),
    timeoutMs: z
      .number()
      .int()
      .positive()
      .max(600_000)
      .optional()
      .describe("run: wait timeout ms (default from terminal settings, max 600000)"),
  })
  .strict();

export const terminalSpec = {
  name: "terminal",
  description:
    "Persistent interactive PTY tabs for commands needing interactive stdin, live terminal visibility, or shell state across calls. Prefer grep, glob and read for file inspection and bash for one-shot commands or background jobs. Each distinct id opens its own tab in the user's Terminal panel. run waits for completion (timeout leaves process alive); write sends raw stdin; read returns scrollback; kill closes the tab; list shows active ids.",
  parametersSchema: terminalParametersSchema,
  schema: z
    .object({
      op: z.enum(["run", "write", "read", "resize", "kill", "list"]).describe("Operation"),
      id: z.string().min(1).optional().describe("Terminal tab id, default 'default'"),
      title: z
        .string()
        .min(1)
        .max(80)
        .optional()
        .describe("Optional human-readable label for the terminal tab"),
      verification: z.boolean().optional(),
      command: z.string().optional().describe("Required for run: shell command to execute"),
      input: z
        .string()
        .optional()
        .describe("Required for write: raw input; include a newline character to submit"),
      cwd: z
        .string()
        .optional()
        .describe("Working directory when creating a terminal; existing terminals keep their cwd"),
      cols: z.number().int().positive().max(500).optional().describe("resize: columns"),
      rows: z.number().int().positive().max(300).optional().describe("resize: rows"),
      timeoutMs: z
        .number()
        .int()
        .positive()
        .max(600_000)
        .optional()
        .describe("run: wait timeout in milliseconds (default from terminal settings, max 600000)"),
    })
    .strict()
    .superRefine((args, context) => {
      if (args.op === "run" && !args.command?.trim()) {
        context.addIssue({ code: "custom", path: ["command"], message: "run needs command" });
      }
      if (args.op === "write" && args.input === undefined) {
        context.addIssue({ code: "custom", path: ["input"], message: "write needs input" });
      }
      if (args.op === "resize" && args.cols === undefined && args.rows === undefined) {
        context.addIssue({ code: "custom", path: ["cols"], message: "resize needs cols or rows" });
      }
    }),
};

export type TerminalArgs = z.infer<typeof terminalSpec.schema>;
