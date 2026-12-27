import { tick } from "svelte";
import { chatAt } from "../run/chat-scope";
import { COMPOSER_FOCUS_EVENT, consumeComposerFocus } from "../ui-polish";

/**
 * What one composer takes from the window: focus requests and Escape meant for its chat.
 * `chat` is undefined for the main composer.
 */
export function listenComposerWindow(
  chat: string | undefined,
  focus: () => void,
  /** True when the key ended something here. */
  dismiss: () => boolean,
): () => void {
  const onFocusRequest = (event: Event): void => {
    if (((event as CustomEvent<string | null>).detail ?? undefined) !== chat) return;
    consumeComposerFocus(chat);
    focus();
  };
  const onEscape = (event: KeyboardEvent): void => {
    if (event.key !== "Escape" || event.defaultPrevented || chatAt(event.target) !== chat) return;
    if (!document.querySelector("dialog[open], :popover-open") && dismiss()) event.preventDefault();
  };
  if (consumeComposerFocus(chat)) void tick().then(focus);
  window.addEventListener(COMPOSER_FOCUS_EVENT, onFocusRequest);
  window.addEventListener("keydown", onEscape);
  return () => {
    window.removeEventListener(COMPOSER_FOCUS_EVENT, onFocusRequest);
    window.removeEventListener("keydown", onEscape);
  };
}
