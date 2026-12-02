import { z } from "zod";
import { ExpectedOutputSchema } from "./outputs";

export const bashSpec = {
  name: "bash",
  description:
    "Run a shell command in a fresh Bash process for builds, tests, git, package managers, and runtime checks (prefer grep, glob, read, edit, write, and apply_patch over shell file/search commands). Chain dependent steps sequentially with && and set cwd instead of relying on cd from earlier calls. TMPDIR and FLECTEN_SCRATCH point to persistent session scratch. Foreground calls snapshot the workspace and kill the process tree on timeout; set background=true for servers or long builds and inspect with jobs; pass expectedOutputs on foreground calls to verify produced files beyond exit code 0.",
  schema: z
    .object({
      command: z.string().min(1).describe("Bash command; quote paths and arguments for the shell"),
      cwd: z
        .string()
        .optional()
        .describe("Working directory, relative to the project or absolute; default project root"),
      timeoutMs: z
        .number()
        .int()
        .positive()
        .max(600_000)
        .optional()
        .describe("Timeout in milliseconds (default 120000, max 600000)"),
      background: z
        .boolean()
        .optional()
        .describe(
          "Run as a background job and return its id at once; manage it with the jobs tool",
        ),
      expectedOutputs: z
        .array(ExpectedOutputSchema)
        .max(30)
        .optional()
        .describe("Foreground only: required output files checked after a zero exit"),
    })
    .strict()
    .superRefine((args, context) => {
      if (args.background && args.expectedOutputs?.length)
        context.addIssue({
          code: "custom",
          path: ["expectedOutputs"],
          message:
            "Output verification requires a foreground command; run a verification command after the job finishes.",
        });
    }),
};

export type BashArgs = z.infer<typeof bashSpec.schema>;
