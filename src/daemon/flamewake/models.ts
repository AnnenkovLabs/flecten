import { stat } from "node:fs/promises";
import { join } from "node:path";
import type {
  FlamewakeDaemonAsk,
  FlamewakeMessage,
  FlamewakeTell,
} from "../../../shared/flamewake";
import { canDescribeImages } from "../../../shared/vision";
import { connectedModels } from "../../app/chats/notes";
import { costOf, maxOutputTokens } from "../../app/provider-state";
import { CONFIG_FILE, loadConfig } from "../../config/load";
import type { HarnessConfig, ModelConfig } from "../../config/schema";
import { addUsage, emptyUsage, type ImagePart, type UserMessage } from "../../core/types/message";
import { HarnessError, MissingKeyError } from "../../errors";
import { formatModelName } from "../../providers/catalog";
import { chatGptPool } from "../../providers/chatgpt/pool";
import { createProvider } from "../../providers/registry";
import type { ModelProvider, ModelRequest } from "../../providers/types";
import { redact } from "../../util/redact";

type Think = Extract<FlamewakeTell, { type: "think" }>;
type UserParts = Exclude<Extract<FlamewakeMessage, { role: "user" }>["content"], string>;

interface LoadedConfig {
  changed: number;
  config: HarnessConfig;
  providers: Map<string, ModelProvider>;
}

function userMessages(parts: UserParts): UserMessage[] {
  const messages: UserMessage[] = [];
  let content: string | undefined;
  let images: ImagePart[] = [];
  for (const part of parts) {
    if (part.type === "image_url") {
      const url = new URL(part.image_url.url);
      const [header, data] = url.pathname.split(",", 2);
      const [mediaType, encoding] = header?.split(";") ?? [];
      if (url.protocol !== "data:" || !mediaType || encoding !== "base64" || data === undefined)
        throw new Error("Expected a base64 image data URL.");
      images.push({ mediaType, data });
    } else if (content === undefined) {
      content = part.text;
    } else if (images.length) {
      messages.push({ role: "user", content, images });
      content = part.text;
      images = [];
    } else {
      content += "\n" + part.text;
    }
  }
  messages.push({ role: "user", content: content ?? "", images });
  return messages;
}

function modelRequest(tell: Think, config: HarnessConfig): ModelRequest {
  const system: string[] = [];
  const messages: ModelRequest["messages"] = [];
  const names = new Map<string, string>();
  for (const message of tell.messages) {
    const { role, content } = message;
    switch (role) {
      case "system":
        system.push(content);
        break;
      case "assistant": {
        const toolCalls = message.tool_calls.map(({ id, function: call }) => {
          names.set(id, call.name);
          return { id, name: call.name, args: JSON.parse(call.arguments) };
        });
        messages.push({ role, content, reasoning: "", toolCalls });
        break;
      }
      case "tool": {
        const toolCallId = message.tool_call_id;
        messages.push({ role, content, toolCallId, name: names.get(toolCallId) ?? "" });
        break;
      }
      case "user":
        if (typeof content === "string") messages.push({ role, content });
        else messages.push(...userMessages(content));
        break;
    }
  }
  return {
    model: tell.model,
    system: system.join("\n\n"),
    messages,
    tools: tell.tools.map(({ function: { name, description, parameters } }) => ({
      name,
      description,
      parameters,
    })),
    maxTokens: Math.min(tell.max_tokens, maxOutputTokens(config)),
    reasoning: tell.effort,
  };
}

export class Models {
  private readonly path: string;
  private readonly requests = new Map<string, AbortController>();
  private cached: LoadedConfig | undefined;
  private loading: Promise<LoadedConfig | undefined> | undefined;

  constructor(
    private readonly profile: string,
    env: Readonly<Record<string, string | undefined>>,
    private readonly send: (ask: FlamewakeDaemonAsk) => void,
  ) {
    this.path = env.FLECTEN_CONFIG?.trim() || join(profile, CONFIG_FILE);
  }

  private async config(fresh: boolean): Promise<LoadedConfig | undefined> {
    if (this.loading) return this.loading;
    const changed = (await stat(this.path).catch(() => undefined))?.mtimeMs;
    if (this.loading) return this.loading;
    if (!fresh && changed !== undefined && this.cached?.changed === changed) return this.cached;
    this.cached = undefined;
    if (changed === undefined) return;

    this.loading = loadConfig(this.profile, this.path)
      .then(async (config) => {
        if (Object.values(config.providers).some(({ signIn }) => signIn === "chatgpt"))
          await chatGptPool.open(this.profile);
        this.cached = { changed, config, providers: new Map() };
        return this.cached;
      })
      .catch(() => undefined)
      .finally(() => {
        this.loading = undefined;
      });
    return this.loading;
  }

  async list(): Promise<Extract<FlamewakeTell, { type: "models" }>> {
    const loaded = await this.config(true);
    if (!loaded) return { type: "models", items: [] };
    const { config } = loaded;
    const items = connectedModels(config).flatMap(({ provider, model, definition }) => {
      const entry = config.providers[provider];
      if (!entry || !canDescribeImages(definition) || (entry.signIn && !chatGptPool.signedIn()))
        return [];
      return [
        {
          provider,
          model,
          providerName: entry.name ?? formatModelName(provider),
          name: definition.name ?? formatModelName(model),
          priced: Boolean(definition.cost && !entry.signIn),
        },
      ];
    });
    return { type: "models", items };
  }

  think(tell: Think): void {
    this.unthink(tell.id);
    const controller = new AbortController();
    this.requests.set(tell.id, controller);
    void this.run(tell, controller.signal)
      .finally(() => {
        if (this.requests.get(tell.id) === controller) this.requests.delete(tell.id);
      })
      .catch(() => undefined);
  }

  unthink(id: string): void {
    this.requests.get(id)?.abort();
  }

  stop(): void {
    for (const controller of this.requests.values()) controller.abort();
  }

  private async run(tell: Think, signal: AbortSignal): Promise<void> {
    const { id, provider, model } = tell;
    let loaded: LoadedConfig | undefined;
    let modelConfig: ModelConfig | undefined;
    let signedInProvider = false;
    let usage = emptyUsage();
    let error: string | null = null;
    let refused = false;
    try {
      loaded = await this.config(false);
      if (signal.aborted) return;
      const definition = loaded?.config.providers[provider];
      modelConfig = definition?.models?.[model];
      if (
        !loaded ||
        !definition ||
        !modelConfig ||
        !Object.hasOwn(definition.models, model) ||
        modelConfig.disabled
      )
        throw new Error(`The model ${provider}/${model} is not set up in Flecten.`);
      signedInProvider = Boolean(definition.signIn);
      const selected = {
        ...loaded.config,
        provider,
        model,
        variant: undefined,
        failover: { enabled: false, providers: [] },
      };
      const key = JSON.stringify([provider, model]);
      let adapter = loaded.providers.get(key);
      if (!adapter) {
        adapter = createProvider(selected).provider;
        loaded.providers.set(key, adapter);
      }
      const indexes = new Map<number, number>();
      const streamedArgs = new Set<number>();
      let nextIndex = 0;
      let completed = 0;
      for await (const event of adapter.stream(modelRequest(tell, selected), signal)) {
        if (signal.aborted) return;
        switch (event.type) {
          case "text":
            this.send({ type: "thought", id, text: event.delta });
            break;
          case "tool_call_progress": {
            let index = indexes.get(event.index);
            if (index === undefined) {
              index = nextIndex++;
              indexes.set(event.index, index);
            }
            if (event.delta) streamedArgs.add(index);
            this.send({
              type: "thought",
              id,
              call: { index, name: event.name, args: event.delta ?? "" },
            });
            break;
          }
          case "tool_call": {
            const index = completed++;
            nextIndex = Math.max(nextIndex, completed);
            if (!streamedArgs.has(index))
              this.send({
                type: "thought",
                id,
                call: { index, name: event.name, args: JSON.stringify(event.args) },
              });
            break;
          }
          case "usage":
            usage = addUsage(usage, event);
            break;
        }
      }
    } catch (failure) {
      if (signal.aborted) return;
      error = redact(failure instanceof Error ? failure.message : String(failure));
      refused =
        failure instanceof MissingKeyError ||
        (failure instanceof HarnessError &&
          "status" in failure &&
          (failure.status === 401 || failure.status === 403));
      if (refused && this.cached === loaded) this.cached = undefined;
    }
    if (signal.aborted) return;
    this.send({
      type: "thought_end",
      id,
      error,
      refused,
      prompt_tokens: usage.input,
      usd: signedInProvider ? 0 : (costOf(usage, modelConfig) ?? 0),
    });
  }
}
