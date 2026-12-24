import { z } from "zod";
import gate from "../../prompts/lines/gate.md" with { type: "text" };
import sentFrom from "../../prompts/lines/sent-from.md" with { type: "text" };
import { LINES_GATE_FAILED } from "../../shared/lines-acts";
import type { ModelChoice } from "../../shared/model-choice";
import { configSecrets, redactSecrets } from "../app/provider-secrets";
import { sessionModelOptions } from "../app/session-model-options";
import { withModelChoice } from "../app/session-models";
import { smallTasksTarget } from "../app/small-tasks";
import type { HarnessConfig } from "../config/schema";
import type { ModelProvider } from "../providers/types";
import { parseModelJson } from "../util/model-json";
import { attached } from "./attachments";
import { compact, type Journal } from "./ledger";
import type { Line } from "./line";
import { render } from "./memory";
import { deviceWords } from "./presence";

export function target(config: HarnessConfig, wanted: ModelChoice | string | null) {
  if (wanted && typeof wanted === "object") return withModelChoice(config, wanted);
  const id = wanted;
  const available = Object.entries(config.providers).flatMap(([provider, entry]) =>
    Object.entries(entry.models)
      .filter(([, m]) => !m.disabled)
      .map(([model]) => ({ provider, model })),
  );
  const choice = id
    ? (available.find((m) => m.provider + "/" + m.model === id || m.model === id) ?? {
        provider: config.provider,
        model: id,
      })
    : (config.conversation?.talker ?? config.conversation?.worker);
  return choice ? withModelChoice(config, choice) : config;
}

const Gate = z.object({
  act: z.boolean(),
  reason: z.string().transform((text) => text.slice(0, 300)),
});

export async function checkGate(line: Line, event: Journal, body: string) {
  const settings = line.home.options.config();
  const config = target(settings, line.book.line.gateModel ?? smallTasksTarget(settings) ?? null);
  try {
    const { provider, model, price } = sessionModelOptions(config, line.home.options.provider);
    const content = [
      "## Event",
      event.kind,
      event.source,
      line.home.presence.describe(),
      body,
      "## Open threads",
      compact(line.book.open),
      "## What lands",
      await line.memory.body("what-lands"),
    ].join("\n\n");
    const signal = AbortSignal.any([line.signal, AbortSignal.timeout(30_000)]);
    let text = "";
    for await (const item of provider.stream(
      {
        model,
        system: gate.trim(),
        messages: [{ role: "user", content }],
        tools: [],
        // Models that cannot turn reasoning off spend it from the same budget.
        maxTokens: 4096,
        reasoning: "none",
      },
      signal,
    )) {
      if (item.type === "text") text += item.delta;
      if (item.type === "usage") event.costUsd = (event.costUsd ?? 0) + (price(item) ?? 0);
    }
    return Gate.parse(parseModelJson(text));
  } catch (error) {
    if (!line.signal.aborted)
      line.home.record({
        type: "error",
        code: "gate_failed",
        sessionId: line.book.sessionId,
        message: redactSecrets(
          `Wake check on ${config.provider}/${config.model}: ${String(error)}`,
          configSecrets(config),
        ),
      });
    // A skipped event is lost for a day through its dedupe key, so a failed gate wakes the line.
    return { act: !line.signal.aborted, reason: LINES_GATE_FAILED };
  }
}

export function voiceProvider(line: Line, provider: ModelProvider): ModelProvider {
  return {
    id: provider.id,
    model: provider.model,
    protection: provider.protection,
    async *stream(request, signal, onRateLimit) {
      if (!request.promptCacheKey) {
        yield* provider.stream(request, signal, onRateLimit);
        return;
      }
      const system = await line.memory.prompt(line.home.options.cwd);
      const messages = request.messages.map((message) => {
        if (message.role !== "user" || !message.sentAt) return message;
        const entry = line.book.journal.findLast((e) => e.sentAt === message.sentAt && e.origin);
        if (!entry?.origin) return message;
        const { device, channel, input, voiceShare } = entry.origin;
        const voice = voiceShare === undefined ? ", by voice" : `, ${voiceShare}% of it by voice`;
        const from = render(sentFrom, {
          device: channel ? line.home.plugins.title(channel) : deviceWords[device],
          input: input === "voice" ? voice : "",
        });
        return {
          ...message,
          content:
            [
              message.content,
              ...(entry.text?.trim() ? (entry.context ?? []) : []).map(attached),
            ].join("\n\n") +
            "\n" +
            from +
            "\nMessage id: " +
            entry.id +
            (entry.actions ? "\n\n" + entry.actions : ""),
        };
      });
      yield* provider.stream({ ...request, system, messages }, signal, onRateLimit);
    },
  };
}
