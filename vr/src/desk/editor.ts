/** The line being typed above the keys. */
export interface Editor {
  readonly text: string;
  readonly caret: number;
  insert(piece: string): void;
  backspace(): void;
  move(by: number): void;
  /** The word left of the caret. */
  prefix(): string;
  complete(word: string): void;
  clear(): void;
}

const letters = new Intl.Segmenter(undefined, { granularity: "word" });

export function createEditor(): Editor {
  let text = "";
  let caret = 0;
  const prefix = (): string => {
    let last = "";
    for (const one of letters.segment(text.slice(0, caret)))
      last = one.isWordLike ? one.segment : "";
    return last;
  };
  return {
    get text() {
      return text;
    },
    get caret() {
      return caret;
    },
    insert(piece) {
      text = text.slice(0, caret) + piece + text.slice(caret);
      caret += piece.length;
    },
    backspace() {
      if (caret === 0) return;
      text = text.slice(0, caret - 1) + text.slice(caret);
      caret--;
    },
    move(by) {
      caret = Math.min(text.length, Math.max(0, caret + by));
    },
    prefix,
    complete(word) {
      const start = caret - prefix().length;
      text = `${text.slice(0, start)}${word} ${text.slice(caret)}`;
      caret = start + word.length + 1;
    },
    clear() {
      text = "";
      caret = 0;
    },
  };
}
