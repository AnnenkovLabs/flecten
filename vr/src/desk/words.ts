import type { BoardLanguage } from "./layouts";

const COMMON: Record<BoardLanguage, string> = {
  en: "the this that with what why when where please make change fix check add remove delete show open close run tests test page file code button error fast slow payment login screen again only also everything nothing work works does should could would about after before because new old first last commit branch build deploy server client function",
  ru: "это что как почему когда где пожалуйста сделай измени исправь проверь добавь убери удали покажи открой закрой запусти тесты тест страницу страница файл код кнопка ошибка быстро медленно оплата вход экран снова только также всё ничего работает должно после перед потому новый старый первый последний коммит ветка сборка сервер клиент функция",
  uk: "це що як чому коли де будь ласка зроби зміни виправ перевір додай прибери видали покажи відкрий закрий запусти тести тест сторінку сторінка файл код кнопка помилка швидко повільно оплата вхід екран знову тільки також усе нічого працює має після перед тому новий старий перший останній коміт гілка збірка сервер клієнт функція",
};

/** Words offered above the keys: what the work is about first, then everyday words. */
export function createSuggestions(extra: () => readonly string[]): {
  learn(text: string): void;
  suggest(prefix: string, language: BoardLanguage): string[];
} {
  const own = new Set<string>();
  const segmenter = new Intl.Segmenter(undefined, { granularity: "word" });
  return {
    learn(text) {
      for (const one of segmenter.segment(text))
        if (one.isWordLike && one.segment.length > 3) own.add(one.segment);
    },
    suggest(prefix, language) {
      if (!prefix) return [];
      const start = prefix.toLocaleLowerCase();
      const found = new Set<string>();
      for (const list of [own, extra(), COMMON[language].split(" ")]) {
        for (const word of list) {
          if (word.length > prefix.length && word.toLocaleLowerCase().startsWith(start))
            found.add(word);
          if (found.size === 3) return [...found];
        }
      }
      return [...found];
    },
  };
}
