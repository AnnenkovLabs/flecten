import { t } from "../text";

export const BOARD_LANGUAGES = ["en", "ru", "uk"] as const;
export type BoardLanguage = (typeof BOARD_LANGUAGES)[number];

export interface KeySpec {
  /** What it types, or a command name. */
  id: string;
  label: string;
  width: number;
  command: boolean;
}

const LETTERS: Record<BoardLanguage, [string, string, string]> = {
  en: ["qwertyuiop=:", "asdfghjkl;'\"", "zxcvbnm,.?"],
  ru: ["йцукенгшщзхъ", "фывапролджэё", "ячсмитьбю."],
  uk: ["йцукенгшщзхї", "фівапролджєґ", "ячсмитьбю."],
};

const chars = (row: string): KeySpec[] =>
  [...row].map((id) => ({ id, label: id, width: 1, command: false }));
const command = (id: string, label: string, width = 1): KeySpec => ({
  id,
  label,
  width,
  command: true,
});

/** Six rows of twelve units: developer keys, digits, three letter rows, space row. */
export function rows(language: BoardLanguage): KeySpec[][] {
  const [top, middle, bottom] = LETTERS[language];
  return [
    [
      command("escape", "Esc"),
      command("tab", "Tab"),
      command("interrupt", "Ctrl C"),
      command("left", "←"),
      command("up", "↑"),
      command("down", "↓"),
      command("right", "→"),
      ...chars("/{}()"),
    ],
    chars("1234567890-_"),
    chars(top),
    chars(middle),
    [command("shift", "⇧"), ...chars(bottom), command("backspace", "⌫")],
    [
      command("language", language.toUpperCase(), 2),
      command("space", t("Space"), 6),
      { id: "!", label: "!", width: 1, command: false },
      command("send", t("Send"), 3),
    ],
  ];
}
