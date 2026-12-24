import { z } from "zod";
import auditDescription from "../../../prompts/tool-description-browser-audit.md" with {
  type: "text",
};
import emulateDescription from "../../../prompts/tool-description-browser-emulate.md" with {
  type: "text",
};
import memoryDescription from "../../../prompts/tool-description-browser-memory.md" with {
  type: "text",
};
import performanceDescription from "../../../prompts/tool-description-browser-performance.md" with {
  type: "text",
};
import stylesDescription from "../../../prompts/tool-description-browser-styles.md" with {
  type: "text",
};
import { AUDIT_CATEGORIES, audit } from "../../browser/devtools/audit";
import { DEVICES, emulate, NETWORKS } from "../../browser/devtools/emulate";
import { compareHeap, retainers, summarizeHeap, takeSnapshot } from "../../browser/devtools/memory";
import {
  lastReport,
  type PerformanceHost,
  recordLoad,
  startRecording,
  stopRecording,
} from "../../browser/devtools/performance";
import { INSIGHTS, insight } from "../../browser/devtools/report";
import { PSEUDO_STATES, styles } from "../../browser/devtools/styles";
import type { Tool, ToolContext } from "../types";
import {
  type DevtoolsHost,
  type DevtoolsTab,
  devtoolsTool,
  element,
  scratch,
} from "./devtools-tool";

const names = <K extends string>(record: Record<K, unknown>) => Object.keys(record) as [K, ...K[]];

async function recorder(tab: DevtoolsTab, context: ToolContext): Promise<PerformanceHost> {
  return {
    page: tab.page,
    cdp: await tab.cdp(),
    network: tab.network,
    dir: await scratch(context),
  };
}

const Ordinal = z.number().int().positive();

export function inspectTools(host: DevtoolsHost): Tool[] {
  return [
    devtoolsTool(host, {
      name: "browser_emulate",
      description: emulateDescription,
      schema: z
        .object({
          device: z.enum(names(DEVICES)).optional().describe("Screen, touch and user agent."),
          width: z.number().int().min(200).max(4_000).optional(),
          height: z.number().int().min(200).max(4_000).optional(),
          scale: z.number().min(0.5).max(5).optional().describe("Device pixel ratio."),
          touch: z.boolean().optional(),
          cpuSlowdown: z.number().min(1).max(20).optional().describe("1 is full speed."),
          network: z.enum(names(NETWORKS)).optional(),
          colorScheme: z.enum(["light", "dark"]).optional(),
          reducedMotion: z.boolean().optional(),
          forcedColors: z.boolean().optional(),
          locale: z.string().min(2).max(35).optional().describe("Such as de-DE."),
          timezone: z.string().min(1).max(64).optional().describe("Such as Asia/Tokyo."),
          latitude: z.number().min(-90).max(90).optional(),
          longitude: z.number().min(-180).max(180).optional(),
          userAgent: z.string().max(500).optional(),
          reset: z.boolean().optional().describe("Undo all emulation first."),
        })
        .strict(),
      async run(change, tab) {
        if ((change.latitude === undefined) !== (change.longitude === undefined))
          throw new Error("Give latitude and longitude together.");
        return emulate(tab.page, await tab.cdp(), change);
      },
    }),
    devtoolsTool(host, {
      name: "browser_styles",
      description: stylesDescription,
      schema: z
        .object({
          ref: z.string().min(1).max(40).describe("Ref of the element in the outline."),
          properties: z
            .array(z.string().min(1).max(60))
            .max(30)
            .optional()
            .describe("CSS properties to explain; default is all that a rule sets."),
          state: z.enum(PSEUDO_STATES).optional().describe("Force this state while reading."),
        })
        .strict(),
      async run({ ref, ...query }, tab) {
        return styles(tab.page, await tab.cdp(), await element(tab, ref), query);
      },
    }),
    devtoolsTool(host, {
      name: "browser_performance",
      description: performanceDescription,
      seconds: 90,
      schema: z
        .object({
          operation: z.enum(["load", "start", "stop", "insight"]),
          name: z.enum(INSIGHTS).optional().describe("With insight: which one."),
        })
        .strict(),
      async run({ operation, name }, tab, context) {
        if (operation === "insight") {
          if (!name) throw new Error(`insight needs name: ${INSIGHTS.join(", ")}.`);
          return insight(lastReport(tab.page), name);
        }
        const recording = await recorder(tab, context);
        if (operation === "load") return recordLoad(recording, context.signal);
        return operation === "start" ? startRecording(recording) : stopRecording(recording);
      },
    }),
    devtoolsTool(host, {
      name: "browser_memory",
      description: memoryDescription,
      seconds: 120,
      schema: z
        .object({
          operation: z.enum(["snapshot", "summary", "compare", "retainers"]),
          snapshot: Ordinal.optional().describe("Snapshot number, default the latest."),
          base: Ordinal.optional().describe(
            "With compare: the earlier one, default the one before.",
          ),
          id: Ordinal.optional().describe("With retainers: object id, written as @123."),
          class: z.string().max(200).optional().describe("With retainers: constructor name."),
          find: z.string().max(200).optional().describe("With summary: constructor name part."),
        })
        .strict(),
      async run(args, tab, context) {
        const { operation, snapshot, base, id, find } = args;
        if (operation === "snapshot")
          return takeSnapshot(tab.page, await tab.cdp(), await scratch(context));
        if (operation === "summary") return summarizeHeap(tab.page, snapshot, find);
        if (operation === "compare") return compareHeap(tab.page, base, snapshot);
        if (id === undefined && !args.class) throw new Error("retainers needs id or class.");
        return retainers(tab.page, { id, className: args.class, number: snapshot });
      },
    }),
    devtoolsTool(host, {
      name: "browser_audit",
      description: auditDescription,
      seconds: 60,
      schema: z
        .object({ only: z.enum(AUDIT_CATEGORIES).optional().describe("One category.") })
        .strict(),
      run: ({ only }, tab, context) => audit(tab.page, tab.console, context.signal, only),
    }),
  ];
}
