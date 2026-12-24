import { marked } from "marked";
import { z } from "zod";
import scenePrompt from "../../prompts/vr-scene.md" with { type: "text" };
import type { HarnessConfig } from "../config/schema";
import { LanguageTagSchema } from "../config/translation";
import { markdownCode } from "../util/markdown";
import { completeAuxiliary } from "./auxiliary-completion";
import { type CommandInput, optionalId } from "./server-input";
import { usagePrice } from "./session-config";
import type { SessionPool } from "./session-pool";
import { smallTasksTarget } from "./small-tasks";

const SceneInput = z.object({
  id: z.string().uuid(),
  question: z.string().max(8000),
  answer: z.string().max(20_000),
  materials: z.string().max(12_000).optional(),
  previous: z.object({ code: z.string().max(60_000), error: z.string().max(4000) }).optional(),
  language: LanguageTagSchema.optional(),
});

export function vrScenes(pool: SessionPool, config: (sessionId: string) => HarnessConfig) {
  const pending = new Map<string, AbortController>();
  return {
    async scene(command: CommandInput) {
      const { id, question, answer, materials, previous, language } = SceneInput.parse(command);
      const sessionId = optionalId(command, "sessionId") ?? pool.getSessionId();
      if (!sessionId) throw new Error("No active session.");
      if (pending.has(id)) throw new Error("Scene request already in progress.");
      const controller = new AbortController();
      pending.set(id, controller);
      const signal = AbortSignal.any([controller.signal, AbortSignal.timeout(120_000)]);
      try {
        return await pool.withHandle(sessionId, async (session) => {
          signal.throwIfAborted();
          const current = config(sessionId);
          const choice = current.vr?.scene;
          const target = (choice && smallTasksTarget(current, choice)) || {
            provider: current.provider,
            model: current.model,
            reasoning: current.reasoning,
            ...(current.variant ? { variant: current.variant } : {}),
          };
          const sections = [`## The person said\n\n${question}`, `## You answered\n\n${answer}`];
          if (materials) sections.push(`## What you can show\n\n${materials}`);
          if (previous) {
            sections.push(
              `## Your previous scene\n\n${markdownCode(previous.code, "js")}`,
              `## It failed with\n\n${previous.error}`,
            );
          }
          if (language) sections.push(`## Language\n\n${language}`);
          const definition = current.providers[target.provider];
          const selected = {
            ...current,
            providers: definition
              ? {
                  ...current.providers,
                  [target.provider]: {
                    ...definition,
                    transport: { ...definition.transport, retries: 0 },
                  },
                }
              : current.providers,
            ...target,
            variant: target.variant,
          };
          const { text, usage, durationMs } = await completeAuxiliary(
            selected,
            target,
            scenePrompt.trim(),
            sections.join("\n\n"),
            signal,
          );
          const route = {
            sessionId,
            purpose: "vr_scene" as const,
            provider: target.provider,
            model: target.model,
          };
          session.accountUsage?.(
            usage
              ? { type: "usage", ...route, usage, durationMs }
              : { type: "usage.unavailable", ...route },
            usagePrice(selected),
          );
          await session.flush();
          let block: string | undefined;
          marked.walkTokens(marked.lexer(text), (token) => {
            if (block === undefined && token.type === "code" && token.codeBlockStyle !== "indented")
              block = token.text;
          });
          const code = block ?? text.trim();
          const value = code.trim();
          return { code: !value || value === "none" ? null : code };
        });
      } finally {
        pending.delete(id);
      }
    },
    cancel(input: unknown) {
      pending.get(SceneInput.shape.id.parse(input))?.abort();
    },
    dispose() {
      for (const controller of pending.values()) controller.abort();
    },
  };
}
