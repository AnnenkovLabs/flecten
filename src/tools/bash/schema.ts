import { z } from "zod";
import { RemoteTargetSchema } from "../jobs/remote-schema";
import { ExpectedOutputSchema } from "./outputs";

const BASH_PUBLIC_OPS = ["run", "list", "read", "write", "wait", "stop"] as const;
const BASH_ALL_OPS = [
  "run",
  "list",
  "read",
  "write",
  "wait",
  "stop",
  "submit",
  "kill",
  "output",
  "status",
] as const;

export const bashParametersSchema = z
  .object({
    op: z
      .enum(BASH_PUBLIC_OPS)
      .optional()
      .describe(
        "Operation (default 'run'): run a command, list jobs/terminals, read output, write PTY stdin, wait for a job, or stop a job/terminal",
      ),
    verification: z
      .boolean()
      .optional()
      .describe("Set true for a foreground run that verifies the task (tests, build or checks)."),
    command: z
      .string()
      .optional()
      .describe("run: shell command to execute; quote paths and arguments"),
    cwd: z
      .string()
      .optional()
      .describe("Working directory, relative to the project or absolute; default project root"),
    timeoutMs: z
      .number()
      .int()
      .positive()
      .max(1_800_000)
      .optional()
      .describe("Timeout in ms (run default 120000 max 600000; wait max 1800000)"),
    background: z
      .boolean()
      .optional()
      .describe("run: start as a background job and return its id immediately"),
    interactive: z
      .boolean()
      .optional()
      .describe("run: execute inside a persistent interactive PTY tab (supports op='write')"),
    id: z
      .string()
      .min(1)
      .optional()
      .describe("Background job id (e.g. job-1) or interactive PTY tab id (default 'default')"),
    title: z.string().min(1).max(80).optional().describe("interactive run: optional tab label"),
    input: z.string().optional().describe("write: raw stdin to send to an interactive PTY"),
    lines: z
      .number()
      .int()
      .positive()
      .max(2_000)
      .optional()
      .describe("read/wait/stop: tail lines for background job logs (default 80)"),
    offset: z
      .number()
      .int()
      .nonnegative()
      .optional()
      .describe("read: character offset into a background job log"),
    expectedOutputs: z
      .array(ExpectedOutputSchema)
      .max(30)
      .optional()
      .describe("Foreground run only: required output files verified after exit code 0"),
  })
  .strict();

export const bashSpec = {
  name: "bash",
  description:
    "Unified shell execution, background jobs, and persistent interactive PTY tabs. Default op='run' executes a command (prefer read/grep/glob/edit/write/apply_patch for file ops). Set background=true for servers/long builds (returns job id) or interactive=true for persistent PTY sessions needing stdin or live state across calls. Manage running jobs and PTY tabs with op='list' | 'read' | 'write' | 'wait' | 'stop' and id. Foreground runs snapshot the workspace, kill process trees on timeout, and support expectedOutputs verification.",
  parametersSchema: bashParametersSchema,
  schema: z
    .object({
      op: z.enum(BASH_ALL_OPS).optional(),
      verification: z.boolean().optional(),
      command: z.string().optional(),
      cwd: z.string().optional(),
      timeoutMs: z.number().int().positive().max(1_800_000).optional(),
      background: z.boolean().optional(),
      interactive: z.boolean().optional(),
      id: z.string().min(1).optional(),
      title: z.string().min(1).max(80).optional(),
      input: z.string().optional(),
      lines: z.number().int().positive().max(2_000).optional(),
      offset: z.number().int().nonnegative().optional(),
      expectedOutputs: z.array(ExpectedOutputSchema).max(30).optional(),
      remote: RemoteTargetSchema.optional(),
      argv: z
        .array(z.string().refine((word) => !word.includes("\0")))
        .min(1)
        .max(1000)
        .optional(),
    })
    .strict()
    .superRefine((args, context) => {
      const op = args.op ?? "run";
      if (op === "run") {
        if (!args.command?.trim()) {
          context.addIssue({
            code: "custom",
            path: ["command"],
            message: "command is required for op='run'",
          });
        }
        if (args.background && args.interactive) {
          context.addIssue({
            code: "custom",
            path: ["interactive"],
            message: "Choose either background=true or interactive=true, not both.",
          });
        }
        if (args.background && args.expectedOutputs?.length) {
          context.addIssue({
            code: "custom",
            path: ["expectedOutputs"],
            message:
              "Output verification requires a foreground command; run a verification command after the job finishes.",
          });
        }
        if (args.timeoutMs !== undefined && args.timeoutMs > 600_000) {
          context.addIssue({
            code: "custom",
            path: ["timeoutMs"],
            message: "run timeoutMs cannot exceed 600000.",
          });
        }
      }
      if (op === "write" && args.input === undefined) {
        context.addIssue({ code: "custom", path: ["input"], message: "write needs input" });
      }
      if ((op === "wait" || op === "output" || op === "status") && args.id === undefined) {
        context.addIssue({ code: "custom", path: ["id"], message: `${op} needs id` });
      }
      if (op === "submit" && (!args.remote || !args.argv)) {
        context.addIssue({ code: "custom", message: "Remote submit requires remote and argv" });
      }
      if (op !== "submit" && (args.remote || args.argv)) {
        context.addIssue({
          code: "custom",
          message: "remote and argv are only valid for op='submit'",
        });
      }
    }),
};

export type BashArgs = z.infer<typeof bashSpec.schema>;
export type BashCommandArgs = Omit<BashArgs, "command"> & { command: string };
