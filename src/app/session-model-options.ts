import { acceptsImages } from "../../shared/vision";
import type { HarnessConfig } from "../config/schema";
import { toolsWaitUpTo } from "../core/session/model-profile";
import { createProvider } from "../providers/registry";
import type { ModelProvider } from "../providers/types";
import { withModelNotes } from "../tools/chats/run";
import { readTool } from "../tools/read/tool";
import { ToolRegistry } from "../tools/registry";
import {
  contextWindow,
  costOf,
  describeProviderError,
  maxOutputTokens,
  modelContext,
  unconfiguredProvider,
} from "./provider-state";
import { inputModalities } from "./service-policy";
import { usagePrice } from "./session-config";
import { visionOptions, visionTarget } from "./vision";

function usableVisionOptions(config: HarnessConfig) {
  try {
    const target = visionTarget(config);
    const variant = config.vision?.variant;
    if (variant) {
      const model = config.providers[target.provider]?.models[target.model];
      if (!model?.variants?.[variant]) return undefined;
    }
    return visionOptions(config);
  } catch {
    return undefined;
  }
}

/** Rebuild model-dependent transport and capabilities from the owning chat's config. */
export function sessionModelOptions(config: HarnessConfig, provider?: ModelProvider) {
  const vision = usableVisionOptions(config);
  return {
    provider: provider ?? configuredProvider(config).provider,
    providerId: config.provider,
    model: config.model,
    maxOutputTokens: maxOutputTokens(config),
    reasoning: config.reasoning,
    variant: config.variant,
    context: modelContext(config),
    price: usagePrice(config),
    priceFor: (provider: string, model: string) => {
      const definition = config.providers[provider]?.models[model];
      return definition
        ? (usage: import("../core/types").Usage) =>
            costOf(
              usage,
              definition,
              provider === config.provider && model === config.model ? config.variant : undefined,
            )
        : undefined;
    },
    modalities: inputModalities(config),
    ...(vision ? { vision } : {}),
  };
}

export function configuredProvider(config: HarnessConfig) {
  try {
    return { provider: createProvider(config).provider, configError: undefined };
  } catch (error) {
    return {
      provider: unconfiguredProvider(error, config.model),
      configError: describeProviderError(error, config.provider, config.providers[config.provider]),
    };
  }
}

/** Keep the shared catalog and authorization while exposing this model's image-read schema. */
export function sessionModelTools(config: HarnessConfig, tools: ToolRegistry): ToolRegistry {
  return new ToolRegistry(
    tools.list().map((tool) => {
      if (tools.source(tool.name) !== "builtin") return tool;
      if (tool.name === "read") return readTool(!acceptsImages(inputModalities(config)));
      return tool.name === "chats" ? withModelNotes(tool, config) : tool;
    }),
    {
      limits: config.tools,
      deferred: tools.deferred,
      waitsUpTo: toolsWaitUpTo(config.model, config.provider, contextWindow(config)),
      authorize: (tool, context) => tools.authorize(tool.name, context),
    },
  );
}

/** A model picked in the window reaches the open chat at once. */
export function chooseModel(app: {
  models: Pick<ReturnType<typeof import("./session-models").sessionModels>, "select">;
  pool: Pick<import("./session-pool").SessionPool, "updateSession" | "publish">;
  options(sessionId?: string): Partial<import("../core/session/options").SessionOptions>;
  info(sessionId?: string): import("./service-types").AppInfo;
}) {
  return async (input: import("./service-types").ModelChoiceInput & { sessionId: string }) => {
    const event = await app.models.select(input.sessionId, input);
    app.pool.updateSession(input.sessionId, app.options(input.sessionId));
    app.pool.publish(event);
    return app.info(input.sessionId);
  };
}
