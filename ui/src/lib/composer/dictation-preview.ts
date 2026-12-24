import type { EditorState } from "@tiptap/pm/state";
import { Decoration, type DecorationSet } from "@tiptap/pm/view";
import { insertTranscript } from "../voice";

/** Draws the words heard so far at the caret, spaced as the final text will be. */
export function decorateDictation(
  drawn: DecorationSet,
  state: EditorState,
  words: string,
): DecorationSet {
  if (!words) return drawn;
  const at = state.selection.$from;
  const before = at.parent.textBetween(0, at.parentOffset, "\n", "\ufffc");
  const text = insertTranscript(before, before.length, words).text.slice(before.length);
  const draw = () => {
    const span = document.createElement("span");
    span.className = "prompt-dictation";
    span.textContent = text;
    return span;
  };
  return drawn.add(state.doc, [Decoration.widget(at.pos, draw, { side: -1, key: text })]);
}
