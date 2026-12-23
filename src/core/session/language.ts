import { translatedPromptStamp } from "../../translation/prompt";
import { LanguageRun } from "../../translation/run";
import { type MessageTime, withTime } from "../message-time";
import type { Event, Message } from "../types";
import { addUsage } from "../types/message";
import { BUDGET_ABORT } from "./budget";
import type { SessionOptions } from "./options";
import type { ActiveRun } from "./runtime";

export function runLanguage(
  options: SessionOptions,
  state: ActiveRun,
  emit: (event: Event) => void,
): LanguageRun | undefined {
  const selected = options.language;
  if (!selected) return undefined;
  return new LanguageRun(
    selected,
    state.controller.signal,
    ({ usage, durationMs, reported }) => {
      if (reported === false) {
        emit({
          type: "usage.unavailable",
          sessionId: state.sessionId,
          purpose: "translation",
          provider: selected.providerId,
          model: selected.client.provider.model,
        });
        emit({ type: "budget", sessionId: state.sessionId, budget: state.budget.unavailable() });
        return;
      }
      state.usage = addUsage(state.usage, usage);
      emit({
        type: "usage",
        sessionId: state.sessionId,
        usage,
        purpose: "translation",
        provider: selected.providerId,
        model: selected.client.provider.model,
        durationMs,
      });
      emit({
        type: "budget",
        sessionId: state.sessionId,
        budget: state.budget.add(usage, selected.price),
      });
      if (state.budget.exhausted()) state.controller.abort(BUDGET_ABORT);
    },
    () =>
      emit({
        type: "translation.failed",
        sessionId: state.sessionId,
        message:
          "Could not translate reply. Showing English original; check your translation model in Settings.",
      }),
  );
}

export async function translatedRunInput(
  language: LanguageRun | undefined,
  prompt: string,
  input: string,
  time: MessageTime,
  history: Message[],
  options: SessionOptions,
  sessionId: string,
  emit: (event: Event) => void,
  resumed?: boolean,
) {
  if (!language) return { modelInput: withTime(input, time), system: options.system };
  const modelInput = withTime(await language.prepare(prompt, input, history, resumed), time);
  const system = await language.system(options.system, options.systemParts);
  emit({
    type: "input.translated",
    sessionId,
    input: modelInput,
    language: language.language,
    ...(options.promptStamp
      ? { system: translatedPromptStamp(system, options.promptStamp, options.tools.staticSpecs()) }
      : {}),
  });
  return { modelInput, system };
}
