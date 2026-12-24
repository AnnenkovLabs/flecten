import { z } from "zod";

const Audience = z.enum(["model", "app"]);
const MetaSchema = z
  .object({
    ui: z
      .object({
        resourceUri: z.unknown().optional(),
        visibility: z.array(Audience).optional().catch(undefined),
      })
      .optional()
      .catch(undefined),
    /** The older flat form of `ui.resourceUri`. */
    "ui/resourceUri": z.unknown().optional(),
  })
  .catch({});

export interface McpToolAppMeta {
  /** `ui://` address of the widget that shows results of the tool. */
  uri?: string;
  model: boolean;
  app: boolean;
}

export function mcpAppMeta(meta: unknown): McpToolAppMeta {
  const parsed = MetaSchema.parse(meta ?? {});
  const uri = parsed.ui?.resourceUri ?? parsed["ui/resourceUri"];
  const visibility = parsed.ui?.visibility ?? Audience.options;
  return {
    ...(typeof uri === "string" && uri.startsWith("ui://") ? { uri } : {}),
    model: visibility.includes("model"),
    app: visibility.includes("app"),
  };
}
