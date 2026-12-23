import { z } from "zod";
import startDescription from "../../../prompts/agent-tools/plan_start.md" with { type: "text" };
import writeDescription from "../../../prompts/agent-tools/plan_write.md" with { type: "text" };
import guide from "../../../prompts/plan-guide.md" with { type: "text" };
import { defineTool, type Tool } from "../../tools/types";
import type { AgentHost } from "./host";
import { editSection, joinTitle, outline, splitTitle } from "./plan/document";
import { draftPath, planWrites, readPlan, writePlan } from "./plan/files";
import { chatOf, PLAN_TOOL, planningSwitch } from "./plan/shared";
import { submitTool } from "./plan/submit";

const MAX_PLAN_CHARS = 100_000;

export function planTools(host: AgentHost): Tool[] {
  const planning = planningSwitch(host);
  return [
    defineTool<{ reason: string }>({
      ...PLAN_TOOL,
      name: "plan_start",
      description: startDescription,
      schema: z.strictObject({
        reason: z.string().trim().min(1).max(400).describe("Why this needs a plan first."),
      }),
      async execute(_args, context) {
        await planning(context, true);
        return { ok: true, output: guide.trim() };
      },
    }),
    defineTool<{ title?: string | undefined; text: string; section?: string | undefined }>({
      ...PLAN_TOOL,
      name: "plan_write",
      description: writeDescription,
      schema: z.strictObject({
        title: z.string().trim().min(1).max(200).optional().describe("Title of the plan."),
        text: z
          .string()
          .max(40_000)
          .describe("Markdown: the whole plan, or the new content of the named section."),
        section: z
          .string()
          .trim()
          .min(1)
          .max(300)
          .optional()
          .describe("Exact heading of the one section to replace."),
      }),
      async execute(args, context) {
        if (!args.section && !args.text.trim())
          return {
            ok: false,
            output: "",
            error: "Send the whole plan in text, or name the section to remove.",
          };
        const path = draftPath(chatOf(context));
        // Calls of one reply run side by side, so each takes its turn before anything else.
        return planWrites.run(async () => {
          await planning(context, true);
          const saved = splitTitle((await readPlan(context.cwd, path)) ?? "");
          const own = args.section ? { body: "" } : splitTitle(args.text);
          const body = args.section ? editSection(saved.body, args.section, args.text) : own.body;
          if (body.length > MAX_PLAN_CHARS)
            return {
              ok: false,
              output: "",
              error: `The plan would pass ${MAX_PLAN_CHARS} characters. Cut what holds no decision.`,
            };
          const title = args.title ?? own.title ?? saved.title;
          await writePlan(context.cwd, path, joinTitle(title, body), context.signal);
          return {
            ok: true,
            output: [`Plan saved to \`${path}\`.`, title && `# ${title}`, outline(body)]
              .filter(Boolean)
              .join("\n\n"),
          };
        }, context.signal);
      },
    }),
    submitTool(host),
  ];
}
