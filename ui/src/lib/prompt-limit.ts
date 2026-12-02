import { MAX_PROMPT_CHARS } from "./desktop";
import { i18n, t } from "./i18n.svelte";
import { toast } from "./toast.svelte";

export function promptTooLongMessage(): string {
  return t("Message is too long (maximum {0} characters).", [
    MAX_PROMPT_CHARS.toLocaleString(i18n.locale),
  ]);
}

/** Rejects prompts larger than the IPC limit, showing an error toast while preserving the draft. */
export function rejectOversizedPrompt(text: string): boolean {
  if (text.length <= MAX_PROMPT_CHARS) return false;
  toast.error(promptTooLongMessage());
  return true;
}
