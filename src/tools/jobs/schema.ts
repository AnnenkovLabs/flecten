import { z } from "zod";
import { RemoteTargetSchema } from "./remote-schema";

const RemoteTargetParamSchema = z
  .object({
    host: z.string(),
    user: z.string().optional(),
    port: z.number().optional(),
    cwd: z.string().describe("Absolute Linux path"),
    python: z.string().optional(),
  })
  .strict();

const jobsParametersSchema = z
  .object({
    op: z.enum(["list", "submit", "status", "output", "wait", "stop"]),
    remote: RemoteTargetParamSchema.optional(),
    argv: z.array(z.string()).optional(),
    id: z.string().optional(),
    lines: z.number().optional().describe("default 80"),
    offset: z.number().optional(),
    timeoutMs: z
      .number()
      .int()
      .positive()
      .max(1_800_000)
      .optional()
      .describe("wait: max ms (default from terminal settings, max 1800000)"),
  })
  .strict();

export const jobsSpec = {
  name: "jobs",
  description:
    "Inspect `bash background=true` jobs or detached SSH jobs. Local auto-notifies; remote needs `status`/`wait` (started != success). `submit` takes `remote` (abs Linux `cwd`) + `argv` and saves `id` first: reuse `id` on error, never resubmit blindly. `status|output|wait|stop` need `id`.",
  schema: z
    .object({
      op: z
        .enum(["list", "submit", "status", "output", "wait", "stop"])
        .describe("Operation. Remote submit uses argv and remote; its id survives reconnects."),
      remote: RemoteTargetSchema.optional().describe(
        "Explicit SSH target for submit. Credentials stay with the host SSH agent.",
      ),
      argv: z
        .array(z.string().refine((word) => !word.includes("\0")))
        .min(1)
        .max(1000)
        .optional()
        .describe("Remote submit: executable and arguments, without shell interpolation"),
      id: z.string().min(1).optional().describe("Job id, as job-1; required except for list"),
      lines: z
        .number()
        .int()
        .positive()
        .max(2000)
        .optional()
        .describe("output and wait: last lines of the log to return, default 80"),
      offset: z
        .number()
        .int()
        .nonnegative()
        .optional()
        .describe("output: return the log from this character offset instead of the tail"),
      timeoutMs: z
        .number()
        .int()
        .positive()
        .max(1_800_000)
        .optional()
        .describe("wait: maximum time to wait in ms (default from terminal settings, max 1800000)"),
    })
    .strict()
    .superRefine((args, context) => {
      if (args.op !== "list" && args.op !== "submit" && args.id === undefined) {
        context.addIssue({ code: "custom", path: ["id"], message: `${args.op} needs id` });
      }
      if (args.op === "submit" && (!args.remote || !args.argv))
        context.addIssue({ code: "custom", message: "Remote submit requires remote and argv" });
      if (args.op !== "submit" && (args.remote || args.argv))
        context.addIssue({
          code: "custom",
          message: "remote and argv are only valid for submit; other operations use the saved id",
        });
    }),
  parametersSchema: jobsParametersSchema,
};

export type JobsArgs = z.infer<typeof jobsSpec.schema>;
