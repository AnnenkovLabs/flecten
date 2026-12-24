import { z } from "zod";
import { ImagesConfigSchema } from "../../shared/image-generation";
import { LinesSettingsSchema } from "../../shared/lines";
import { ModelChoiceSchema } from "../../shared/model-choice";
import { ProviderProtectionSchema } from "../../shared/provider-protection";
import { canDescribeImages } from "../../shared/vision";
import { WebSearchConfigSchema } from "../../shared/web-search";
import { REASONING_EFFORTS } from "../core/types/reasoning";
import { McpHttpServerConfigSchema, McpStdioServerConfigSchema } from "../mcp/config";
import {
  ForcedToolChoiceSchema,
  ModelCompatSchema,
  ReasoningReplaySchema,
  ThinkingParamSchema,
} from "./model-compat";
import { ConversationConfigSchema, validateRoleModels } from "./model-roles";
import { ModulesConfigSchema } from "./modules";
import {
  BudgetsConfigSchema,
  CheckpointsConfigSchema,
  CommandsConfigSchema,
  FailoverConfigSchema,
  type FailoverTargetSchema,
  type HookCommandSchema,
  HooksConfigSchema,
  ModesConfigSchema,
  OnboardingConfigSchema,
  type PermissionActionSchema,
  type PermissionPolicySchema,
  type PermissionRuleConfigSchema,
  PermissionsConfigSchema,
  SandboxConfigSchema,
  SandboxesConfigSchema,
  SessionsConfigSchema,
  SubagentsConfigSchema,
  TelemetryConfigSchema,
  TerminalConfigSchema,
  UpdateConfigSchema,
} from "./schema-sections";
import { SkillsConfigSchema } from "./skills";
import { SmallTasksConfigSchema } from "./small-tasks";
import { TranslationConfigSchema } from "./translation";
import { TwinConfigSchema } from "./twin";
import { VisionConfigSchema } from "./vision";
import { VoiceConfigSchema } from "./voice";

export * from "./model-compat";
export * from "./schema-sections";

export const CONFIG_SCHEMA_VERSION = 4;

export const ProtocolSchema = z.enum([
  "openai-chat",
  "openai-responses",
  "anthropic-messages",
  "gemini",
]);

export const ReasoningEffortSchema = z.enum(REASONING_EFFORTS);

export const ReasoningModeSchema = z.enum(["effort", "budget", "toggle", "none"]);

export const ModelCostSchema = z.object({
  input: z.number().nonnegative(),
  output: z.number().nonnegative(),
  cacheRead: z.number().nonnegative().optional(),
  cacheWrite: z.number().nonnegative().optional(),
});

export const ModelVariantSchema = z.object({
  name: z.string().min(1).optional(),
  reasoning: ReasoningEffortSchema.optional(),
  temperature: z.number().min(0).max(2).optional(),
  maxOutputTokens: z.number().int().positive().optional(),
  cost: ModelCostSchema.optional(),
  headers: z.record(z.string(), z.string()).optional(),
  body: z.record(z.string(), z.unknown()).optional(),
});

export const StructuredOutputFormatSchema = z.object({
  name: z.string().min(1).max(64).default("output"),
  schema: z.record(z.string(), z.unknown()),
  strict: z.boolean().default(true),
});

export const ModelConfigSchema = z
  .object({
    name: z.string().min(1).optional(),
    apiId: z.string().min(1).optional(),
    quotaGroup: z.string().trim().min(1).max(256).optional(),
    protocol: ProtocolSchema.optional(),
    context: z.number().int().positive().optional(),
    input: z.number().int().positive().optional(),
    output: z.number().int().positive().optional(),
    tools: z.boolean().optional(),
    reasoning: z.boolean().optional(),
    reasoningMode: ReasoningModeSchema.optional(),
    reasoningLevels: z.array(ReasoningEffortSchema).optional(),
    reasoningBudget: z.number().int().positive().optional(),
    reasoningToggle: z.boolean().optional(),
    vision: z.boolean().optional(),
    temperature: z.boolean().optional(),
    structuredOutput: z.union([z.boolean(), StructuredOutputFormatSchema]).optional(),
    audio: z.boolean().optional(),
    pdf: z.boolean().optional(),
    computerUse: z.boolean().optional(),
    promptCache: z.boolean().optional(),
    parallelToolCalls: z.boolean().optional(),
    interleavedReasoning: z.boolean().optional(),
    maxTokensParameter: z.enum(["auto", "max_tokens", "max_completion_tokens"]).optional(),
    failoverModels: z.array(z.string().min(1)).max(16).optional(),
    disabled: z.boolean().optional(),
    headers: z.record(z.string(), z.string()).optional(),
    extraBody: z.record(z.string(), z.unknown()).optional(),
    cost: ModelCostSchema.optional(),
    knowledge: z.string().optional(),
    releaseDate: z.string().optional(),
    openWeights: z.boolean().optional(),
    attachment: z.boolean().optional(),
    canonicalId: z.string().optional(),
    /** Set when this id is one reasoning level of that base model; derived on load. */
    effortOf: z.string().optional(),
    modalities: z
      .object({
        input: z.array(z.string()).optional(),
        output: z.array(z.string()).optional(),
      })
      .optional(),
    variants: z.record(z.string(), ModelVariantSchema).optional(),
    compat: ModelCompatSchema.optional(),
    verified: z
      .object({
        text: z.boolean().optional(),
        tools: z.boolean().optional(),
        reasoning: z.boolean().optional(),
        at: z.string().optional(),
      })
      .optional(),
    source: z.string().optional(),
  })
  .superRefine((model, context) => {
    if (model.context !== undefined && model.output !== undefined && model.output > model.context) {
      context.addIssue({
        code: "custom",
        path: ["output"],
        message: `output limit ${model.output} exceeds context window ${model.context}`,
      });
    }
    if (model.input !== undefined && model.context !== undefined && model.input > model.context) {
      context.addIssue({
        code: "custom",
        path: ["input"],
        message: `input limit ${model.input} exceeds context window ${model.context}`,
      });
    }
  });

export const ProviderTransportConfigSchema = z.object({
  timeoutMs: z.number().int().positive().max(600_000).optional(),
  idleTimeoutMs: z.number().int().positive().max(600_000).optional(),
  retries: z.number().int().min(0).max(10).optional(),
});

export const TransportConfigSchema = z.object({
  timeoutMs: z.number().int().positive().max(600_000).default(120_000),
  idleTimeoutMs: z.number().int().positive().max(600_000).default(60_000),
  retries: z.number().int().min(0).max(10).default(2),
});

export const ProviderConfigSchema = z
  .object({
    protocol: ProtocolSchema,
    protocolBaseUrls: z
      .object({
        "openai-chat": z.string().min(1).optional(),
        "openai-responses": z.string().min(1).optional(),
        "anthropic-messages": z.string().min(1).optional(),
        gemini: z.string().min(1).optional(),
      })
      .optional(),
    protection: ProviderProtectionSchema.optional(),
    baseUrl: z.string().min(1),
    signIn: z.literal("chatgpt").optional(),
    proxy: z.string().min(1).optional(),
    transportTimeoutMs: z.number().int().positive().max(600_000).optional(),
    transport: ProviderTransportConfigSchema.optional(),
    failoverModels: z.array(z.string().min(1)).max(16).optional(),
    apiKeyEnv: z.string().min(1).optional(),
    apiKey: z.string().min(1).optional(),
    name: z.string().min(1).optional(),
    headers: z.record(z.string(), z.string()).default({}),
    models: z.record(z.string(), ModelConfigSchema).default({}),
    modelAutoRefresh: z
      .object({
        enabled: z.boolean().default(false),
        overwriteManual: z.boolean().default(false),
      })
      .optional(),
    // Each field tracks its last automatic value; protected fields may come from older imports.
    modelMetadataBaseline: z.record(z.string(), z.object(ModelConfigSchema.shape)).optional(),
    reasoningReplay: ReasoningReplaySchema.default("auto"),
    reasoningDetails: z.enum(["auto", "always", "never"]).default("auto"),
    thinking: z.enum(["auto", "enabled", "disabled"]).default("auto"),
    thinkingParam: ThinkingParamSchema.default("auto"),
    thinkingKeep: z.enum(["auto", "all", "none"]).default("auto"),
    clearThinking: z.enum(["auto", "keep", "clear"]).default("auto"),
    preserveThinking: z.enum(["auto", "on", "off"]).default("auto"),
    promptCaching: z.boolean().default(true),
    promptCacheTtl: z.enum(["5m", "1h"]).optional(),
    streamUsage: z.boolean().default(true),
    strictTools: z.boolean().default(false),
    forcedToolChoice: ForcedToolChoiceSchema.optional(),
    parallelToolCalls: z.boolean().optional(),
    promptCacheKey: z.string().min(1).optional(),
    maxOutputTokens: z.number().int().positive().optional(),
    extraBody: z.record(z.string(), z.unknown()).optional(),
    auth: z
      .object({
        command: z.string().min(1),
        args: z.array(z.string()).default([]),
        timeoutMs: z.number().int().positive().default(5000),
        refreshIntervalMs: z.number().int().positive().default(300000),
      })
      .optional(),
  })
  .superRefine((config, context) => {
    const ids = new Map<string, string>();
    const apiIds = new Map<string, string>();
    for (const [id, model] of Object.entries(config.models)) {
      const key = id.trim().toLowerCase();
      const previous = ids.get(key);
      if (previous !== undefined) {
        context.addIssue({
          code: "custom",
          path: ["models", id],
          message: `duplicate model id "${id}" (also "${previous}")`,
        });
      } else {
        ids.set(key, id);
      }
      if (model.apiId) {
        const apiKey = model.apiId.trim().toLowerCase();
        const apiPrevious = apiIds.get(apiKey);
        if (apiPrevious !== undefined) {
          context.addIssue({
            code: "custom",
            path: ["models", id, "apiId"],
            message: `duplicate apiId "${model.apiId}" (also used by "${apiPrevious}")`,
          });
        } else {
          apiIds.set(apiKey, id);
        }
      }
    }
  });

const McpEnvSchema = z
  .record(z.string().min(1).max(128), z.string().max(8192))
  .default({})
  .refine((env) => Object.keys(env).length <= 64, "at most 64 environment variables");

const McpHttpConfigForSettingsSchema = McpHttpServerConfigSchema.extend({
  env: McpEnvSchema,
});

export const McpServerConfigSchema = z.union([
  McpHttpConfigForSettingsSchema,
  McpStdioServerConfigSchema,
]);

export const McpConfigSchema = z
  .object({
    servers: z.record(z.string(), McpServerConfigSchema).default({}),
  })
  .default({ servers: {} })
  .superRefine((config, context) => {
    const names = Object.keys(config.servers);
    if (names.length > 32) {
      context.addIssue({ code: "custom", message: "at most 32 MCP servers" });
    }
    for (const name of names) {
      if (!/^[a-z0-9][a-z0-9_-]{0,31}$/.test(name)) {
        context.addIssue({
          code: "custom",
          path: ["servers", name],
          message: "server id must use lowercase letters, digits, _ or - and be at most 32 chars",
        });
      }
    }
  });

const ContextConfigSchema = z
  .object({
    window: z.number().int().positive().default(200_000),
    workingSetTokens: z.number().int().positive().optional(),
    reserve: z.number().int().nonnegative().default(16_000),
    promptBudget: z.number().int().positive().default(32_000).optional(),
    compactWarn: z
      .tuple([z.number().min(0).max(100), z.number().min(0).max(100), z.number().min(0).max(100)])
      .default([70, 85, 95])
      .optional(),
    outputBudgetRatio: z.number().positive().max(1).default(0.1).optional(),
  })
  .default({
    window: 200_000,
    reserve: 16_000,
    promptBudget: 32_000,
    compactWarn: [70, 85, 95],
    outputBudgetRatio: 0.1,
  });

type ContextConfigOutput = {
  window: number;
  reserve: number;
  workingSetTokens?: number;
  promptBudget?: number;
  compactWarn?: [number, number, number];
  outputBudgetRatio?: number;
};
export const HarnessConfigSchema = z
  .object({
    schemaVersion: z.literal(CONFIG_SCHEMA_VERSION).default(CONFIG_SCHEMA_VERSION).optional(),
    useDefaults: z.boolean().default(true),
    permissions: PermissionsConfigSchema.optional(),
    sandbox: SandboxConfigSchema.optional(),
    lines: LinesSettingsSchema.optional(),
    /** Only read by a server host: how it names itself to the computers linked to it. */
    server: z.object({ name: z.string().min(1).max(80).optional() }).optional(),
    provider: z.string().min(1).default("openai"),
    model: z.string().min(1).default("gpt-5.1"),
    variant: z.string().min(1).optional(),
    reasoning: ReasoningEffortSchema.optional(),
    providers: z.record(z.string(), ProviderConfigSchema).default({}),
    voice: VoiceConfigSchema.optional(),
    vr: z.object({ scene: ModelChoiceSchema.optional() }).optional(),
    vision: VisionConfigSchema.optional(),
    webSearch: WebSearchConfigSchema.optional(),
    images: ImagesConfigSchema.optional(),
    smallTasks: SmallTasksConfigSchema.optional(),
    twin: TwinConfigSchema.optional(),
    translation: TranslationConfigSchema.optional(),
    conversation: ConversationConfigSchema,
    skills: SkillsConfigSchema.optional(),
    failover: FailoverConfigSchema.optional(),
    transport: TransportConfigSchema.optional(),
    mcp: McpConfigSchema,
    hooks: HooksConfigSchema,
    terminal: TerminalConfigSchema,
    checkpoints: CheckpointsConfigSchema,
    sessions: SessionsConfigSchema,
    sandboxes: SandboxesConfigSchema,
    budgets: BudgetsConfigSchema,
    update: UpdateConfigSchema,
    telemetry: TelemetryConfigSchema,
    onboarding: OnboardingConfigSchema,
    modules: ModulesConfigSchema.optional(),
    commands: CommandsConfigSchema,
    modes: ModesConfigSchema,
    subagents: SubagentsConfigSchema,
    ui: z
      .object({
        sendShortcut: z.enum(["enter", "modifier-enter"]).default("enter"),
        followUpBehavior: z.enum(["queue", "steer"]).default("queue"),
      })
      .default({ sendShortcut: "enter", followUpBehavior: "queue" })
      .optional(),
    /** Zero uses the selected model's output limit. */
    maxOutputTokens: z.number().int().nonnegative().default(0),
    catalog: z
      .object({
        autoRefresh: z.boolean().default(true),
        ttlMs: z.number().int().positive().default(43_200_000),
      })
      .default({ autoRefresh: true, ttlMs: 43_200_000 }),
    context: ContextConfigSchema as unknown as z.ZodType<
      ContextConfigOutput,
      z.input<typeof ContextConfigSchema>
    >,
    loop: z
      .object({
        maxTurns: z.number().int().nonnegative().default(0),
        continuations: z.number().int().nonnegative().default(8),
        parallelTools: z.boolean().default(true),
        stepReflection: z.boolean().optional(),
        reasoningSandwich: z.boolean().optional(),
      })
      .default({ maxTurns: 0, continuations: 8, parallelTools: true }),
    tools: z
      .object({
        maxOutputBytes: z.number().int().positive().default(50_000),
        maxOutputLines: z.number().int().positive().default(2000),
        bashTimeoutMs: z.number().int().positive().default(120_000),
        readLimitLines: z.number().int().positive().default(2000),
        retryAttempts: z.number().int().min(0).max(10).default(1).optional(),
        retryBackoffMs: z.number().int().nonnegative().max(60_000).default(500).optional(),
        outputBudgetRatio: z.number().positive().max(1).default(0.1).optional(),
      })
      .default({
        maxOutputBytes: 50_000,
        maxOutputLines: 2000,
        bashTimeoutMs: 120_000,
        readLimitLines: 2000,
        retryAttempts: 1,
        retryBackoffMs: 500,
        outputBudgetRatio: 0.1,
      }),
  })
  .strict()
  .superRefine((config, context) => {
    validateRoleModels(config, context);
    if (config.vision?.model) {
      const model =
        config.providers[config.vision.provider || config.provider]?.models[config.vision.model];
      if (!model || model.disabled || !canDescribeImages(model))
        context.addIssue({
          code: "custom",
          path: ["vision", "model"],
          message: "Select a configured model with image input",
        });
      if (config.vision.variant && !model?.variants?.[config.vision.variant])
        context.addIssue({
          code: "custom",
          path: ["vision", "variant"],
          message: "Select a configured variant for the image description model",
        });
    }
    if (config.smallTasks?.model) {
      const provider = config.providers[config.smallTasks.provider || config.provider];
      const model = provider?.models[config.smallTasks.model];
      if (!provider || (Object.keys(provider.models).length > 0 && !model) || model?.disabled)
        context.addIssue({
          code: "custom",
          path: ["smallTasks", "model"],
          message: "Select an enabled model for small tasks",
        });
      if (config.smallTasks.variant && !model?.variants?.[config.smallTasks.variant])
        context.addIssue({
          code: "custom",
          path: ["smallTasks", "variant"],
          message: "Select a configured variant for the small tasks model",
        });
    }
    const translation = config.translation;
    if (translation?.enabled && !config.conversation?.enabled) {
      const provider = config.providers[translation.provider];
      const model = provider?.models[translation.model];
      if (!provider || !model || model.tools === false)
        context.addIssue({
          code: "custom",
          path: ["translation", "model"],
          message: "Select a configured translation model with tool calling support",
        });
    }
    const failover = config.failover;
    if (failover?.enabled && failover.providers.length === 0) {
      context.addIssue({
        code: "custom",
        path: ["failover", "providers"],
        message: "enabled failover requires at least one provider/model target",
      });
    }
  });

export type HarnessConfig = z.infer<typeof HarnessConfigSchema>;
export type TerminalConfig = z.infer<typeof TerminalConfigSchema>;
export type CheckpointsConfig = z.infer<typeof CheckpointsConfigSchema>;
export type SessionsConfig = z.infer<typeof SessionsConfigSchema>;
export type BudgetsConfig = z.infer<typeof BudgetsConfigSchema>;
export type UpdateConfig = z.infer<typeof UpdateConfigSchema>;
export type TelemetryConfig = z.infer<typeof TelemetryConfigSchema>;
export type OnboardingConfig = z.infer<typeof OnboardingConfigSchema>;
export type CommandsConfig = z.infer<typeof CommandsConfigSchema>;
export type ModesConfig = z.infer<typeof ModesConfigSchema>;
export type SubagentsConfig = z.infer<typeof SubagentsConfigSchema>;
export type HooksConfig = z.infer<typeof HooksConfigSchema>;
export type HookCommand = z.infer<typeof HookCommandSchema>;
export type PermissionPolicy = z.infer<typeof PermissionPolicySchema>;
export type PermissionAction = z.infer<typeof PermissionActionSchema>;
export type PermissionRuleConfig = z.infer<typeof PermissionRuleConfigSchema>;
export type PermissionsConfig = z.infer<typeof PermissionsConfigSchema>;
export type SandboxConfig = z.infer<typeof SandboxConfigSchema>;
export type McpConfig = z.infer<typeof McpConfigSchema>;
export type McpServerConfig = z.infer<typeof McpServerConfigSchema>;
export type ProviderConfig = z.infer<typeof ProviderConfigSchema>;
export type ProviderTransportConfig = z.infer<typeof ProviderTransportConfigSchema>;
export type TransportConfig = z.infer<typeof TransportConfigSchema>;
export type FailoverConfig = z.infer<typeof FailoverConfigSchema>;
export type FailoverTargetConfig = z.infer<typeof FailoverTargetSchema>;
export type StructuredOutputFormat = z.infer<typeof StructuredOutputFormatSchema>;
export type ModelConfig = z.infer<typeof ModelConfigSchema>;
export type Protocol = z.infer<typeof ProtocolSchema>;
export type ReasoningEffortName = z.infer<typeof ReasoningEffortSchema>;
export type ModelCost = z.infer<typeof ModelCostSchema>;
export type ModelVariant = z.infer<typeof ModelVariantSchema>;
export type TwinConfig = z.infer<typeof TwinConfigSchema>;
export type WebSearchConfig = z.infer<typeof WebSearchConfigSchema>;
export type ProviderAuth = z.infer<typeof ProviderConfigSchema>["auth"];
