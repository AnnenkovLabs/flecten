import { z } from "zod";
import description from "../../../prompts/agent-tools/monitor_command_output.md" with {
  type: "text",
};
import { startBackgroundBash } from "../../tools/bash/background";
import { defineTool, type Tool } from "../../tools/types";
import type { AgentHost } from "./host";

const DEFAULT_MINUTES = 30;

export function monitorTools(host: AgentHost): Tool[] {
  return [
    defineTool({
      name: "monitor_command_output",
      description: description.trim(),
      group: "background",
      loading: "common",
      roles: ["worker"],
      mutating: true,
      permission: () => "shell",
      schema: z.strictObject({
        command: z.string().min(1).describe("Shell command; each line it prints is an event"),
        description: z
          .string()
          .min(1)
          .max(120)
          .describe("What is being watched, named in each event"),
        timeoutMinutes: z
          .number()
          .int()
          .min(1)
          .max(1440)
          .describe(`Stops after this long; default ${DEFAULT_MINUTES}`)
          .optional(),
      }),
      async execute(args, context) {
        const { monitors } = host;
        const { terminals, providerProtection } = context;
        if (!monitors || !terminals)
          return { ok: false, output: "", error: "Monitors need the Flecten app to be open." };
        const minutes = args.timeoutMinutes ?? DEFAULT_MINUTES;
        const feed = monitors.monitor(
          context.approvalSessionId ?? context.sessionId,
          args.description,
          minutes,
          providerProtection ? (line) => providerProtection.vault.protect(line) : undefined,
        );
        const result = await startBackgroundBash(
          { command: args.command, background: true, timeoutMs: minutes * 60_000 },
          context,
          context.cwd,
          { onOutput: feed.output, persistent: false },
        );
        const started = result.ok ? (result.data as { job: { id: string } }) : undefined;
        const job = started && terminals.getJob(started.job.id);
        if (!job) return result;
        feed.attach(job);
        return {
          ...result,
          output: `Watching as background job ${job.id} for up to ${minutes} minutes. What it prints brings you back to this chat, so carry on or end your turn. Stop it with bash op="stop" and id="${job.id}".`,
        };
      },
    }),
  ];
}
