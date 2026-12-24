import type { Touch } from "../contracts";
import {
  createBoard,
  FRAME,
  fit,
  INK,
  input,
  PAD,
  SANS,
  SOFT,
  type Surface,
  TYPE,
} from "../surface";
import { t } from "../text";
import type { Editor } from "./editor";
import type { BoardLanguage } from "./layouts";
import { rest } from "./place";
import { tap } from "./sound";
import type { createSuggestions } from "./words";

/** What the board over the keys shows right now. */
interface LineState {
  language: BoardLanguage;
  /** The heading of a question the board asks. */
  title: string | undefined;
  /** Words per minute of the last sentence, while it is shown. */
  speed: number | undefined;
}

/** The board behind the keys: the typed line, word suggestions and the heading of a question. */
export function createLine(
  touch: Touch,
  editor: Editor,
  suggestions: ReturnType<typeof createSuggestions>,
  state: () => LineState,
): { board: Surface; fit(): void } {
  const height = () => 100 + 2 * FRAME + (state().title === undefined ? 0 : 22);
  const board = createBoard({
    width: 440,
    height: height(),
    touch,
    tap: () => tap("paper", 0.6),
    paint({ g, w, button }) {
      const { language, title, speed } = state();
      const top = PAD + (title === undefined ? 0 : 22);
      if (title !== undefined) {
        g.fillStyle = INK;
        g.font = `800 15px ${SANS}`;
        g.fillText(fit(g, title, w - 2 * PAD), PAD, PAD + 11);
      }
      input(g, {
        x: PAD,
        y: top,
        w: w - 2 * PAD - (speed === undefined ? 0 : 140),
        h: 32,
        text: editor.text,
        caret: editor.caret,
        placeholder: title ?? t("Type here"),
        size: 17,
      });
      if (speed !== undefined) {
        g.fillStyle = SOFT;
        g.font = `600 ${TYPE.body}px ${SANS}`;
        g.textAlign = "right";
        g.fillText(t("{count} words per minute", { count: speed }), w - PAD, top + 21);
        g.textAlign = "left";
      }
      const step = (w - 2 * PAD + 8) / 3;
      suggestions.suggest(editor.prefix(), language).forEach((word, i) => {
        button({
          id: String(i),
          x: PAD + i * step,
          y: top + 42,
          w: step - 8,
          h: 30,
          tone: "plum",
          label: word,
          press() {
            editor.complete(word);
            board.redraw();
          },
        });
      });
    },
  });
  rest(board.object, board.height, 0.55);
  return {
    board,
    /** Takes the size of what it shows, with or without a heading. */
    fit() {
      board.setSize(440, height());
      rest(board.object, board.height, 0.55);
    },
  };
}
