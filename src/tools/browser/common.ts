import { z } from "zod";
import actDescription from "../../../prompts/tool-description-browser-act.md" with { type: "text" };
import closeDescription from "../../../prompts/tool-description-browser-close.md" with {
  type: "text",
};
import goDescription from "../../../prompts/tool-description-browser-go.md" with { type: "text" };
import loginDescription from "../../../prompts/tool-description-browser-login.md" with {
  type: "text",
};
import lookDescription from "../../../prompts/tool-description-browser-look.md" with {
  type: "text",
};
import readDescription from "../../../prompts/tool-description-browser-read.md" with {
  type: "text",
};
import shotDescription from "../../../prompts/tool-description-browser-shot.md" with {
  type: "text",
};
import tabsDescription from "../../../prompts/tool-description-browser-tabs.md" with {
  type: "text",
};
import type { BrowserService, ServiceCallArgs, ServiceCallName } from "../../browser/service";
import { StepFieldsSchema, StepSchema } from "../../browser/steps";
import { defineTool, type Tool, type ToolContext, type ToolDefinition } from "../types";
import { openableUrl, readableFile } from "./access";
import { approve } from "./approve";
import { pageText } from "./page-text";
import { downloadFolder, toolResult, withPicture } from "./result";

/** The tools both modes have. They wait until `browser_open` loads them. */

const ref = z.string().min(1).max(32).optional().describe("Element from browser_look.");
const find = z.string().min(1).max(200).optional();
const url = z.string().min(1).max(8192).optional().describe("Address to open.");
const Steps = <T extends z.ZodType>(step: T) =>
  z.object({ steps: z.array(step).min(1).max(20).describe("Done in this order.") }).strict();

type Definition<T> = Omit<ToolDefinition<T>, "group" | "opensWith" | "permission"> & {
  permission?: NonNullable<ToolDefinition<T>["permission"]>;
};

function browserTool<T>(definition: Definition<T>): Tool {
  return defineTool<T>({
    permission: () => "network",
    ...definition,
    description: definition.description.trim(),
    group: "browser",
    opensWith: "browser_open",
  });
}

export function commonTools(service: BrowserService): Tool[] {
  const call = async <Name extends ServiceCallName>(
    context: ToolContext,
    name: Name,
    args: ServiceCallArgs[Name],
  ) =>
    service.call(context.sessionId, name, args, context.signal, {
      folder: await downloadFolder(context),
      alive: () => context.reportProgress?.(),
      approve: ({ site, username }) =>
        approve(context, {
          tool: "browser_login",
          action: "network",
          target: `${username || "the saved account"} on ${site}`,
        }),
    });

  /** Links of a page are told without its site, so an address may start with a slash. */
  const address = (input: string, context: ToolContext) =>
    openableUrl(input, context, service.session(context.sessionId)?.active()?.url);

  return [
    browserTool({
      name: "browser_go",
      description: goDescription,
      schema: z
        .object({ url, to: z.enum(["back", "forward", "reload"]).optional() })
        .strict()
        .refine((args) => (args.url === undefined) !== (args.to === undefined), "Give url or to."),
      async execute(args, context) {
        const target = args.url ? { url: await address(args.url, context) } : { to: args.to };
        return toolResult(await call(context, "go", target));
      },
    }),
    browserTool({
      name: "browser_look",
      description: lookDescription,
      schema: z
        .object({
          find: find.describe("Only the lines with this text."),
          ref,
          all: z.boolean().optional().describe("The long outline, up to 40,000 characters."),
        })
        .strict(),
      async execute(args, context) {
        return toolResult(await call(context, "look", args));
      },
    }),
    browserTool({
      name: "browser_read",
      description: readDescription,
      schema: z
        .object({
          find: find.describe("Only the passages with this text."),
          ref,
          from: z.number().int().min(0).optional().describe("Where the next part starts."),
        })
        .strict(),
      async execute(args, context) {
        const reply = await call(context, "read", { ref: args.ref, whole: Boolean(args.find) });
        const text = reply.ok ? `${reply.text}\n\n${pageText(reply, args)}` : reply.text;
        return toolResult(reply, text);
      },
    }),
    browserTool({
      name: "browser_act",
      description: actDescription,
      schema: Steps(StepSchema),
      parametersSchema: Steps(StepFieldsSchema),
      mutating: true,
      async execute({ steps }, context) {
        const checked = await Promise.all(
          steps.map(async (step) =>
            step.paths
              ? {
                  ...step,
                  paths: await Promise.all(step.paths.map((path) => readableFile(path, context))),
                }
              : step,
          ),
        );
        return toolResult(await call(context, "act", { steps: checked }));
      },
    }),
    browserTool({
      name: "browser_tabs",
      description: tabsDescription,
      schema: z
        .object({
          operation: z.enum(["list", "new", "select", "close"]),
          id: z.number().int().positive().optional().describe("Tab to select or close."),
          url,
        })
        .strict()
        .refine((args) => args.operation !== "select" || args.id !== undefined, "select needs id."),
      permission: (args) => (args.operation === "list" ? null : "network"),
      async execute(args, context) {
        const target = args.url ? await address(args.url, context) : undefined;
        return toolResult(await call(context, "tabs", { ...args, url: target }));
      },
    }),
    browserTool({
      name: "browser_shot",
      description: shotDescription,
      schema: z.object({ ref, full: z.boolean().optional().describe("The whole page.") }).strict(),
      async execute(args, context) {
        const reply = await call(context, "shot", args);
        const bytes = reply.images?.[0]?.bytes;
        const result = toolResult(reply);
        return bytes ? withPicture(result, bytes, context) : result;
      },
    }),
    browserTool({
      name: "browser_login",
      description: loginDescription,
      schema: z
        .object({
          username: z.string().min(1).max(320).optional().describe("Which saved account."),
          submit: z.boolean().optional().describe("Send the form, true by default."),
          create: z.boolean().optional().describe("Sign up with a new strong password."),
          passkey: z.boolean().optional().describe("Answer the passkey request of the page."),
        })
        .strict(),
      mutating: true,
      async execute(args, context) {
        return toolResult(await call(context, "login", args));
      },
    }),
    browserTool({
      name: "browser_close",
      description: closeDescription,
      schema: z.object({}).strict(),
      permission: () => null,
      async execute(_args, context) {
        return toolResult(await call(context, "close", {}));
      },
    }),
  ];
}
