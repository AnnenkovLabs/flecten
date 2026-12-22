// Compaction row and context meter. Keep runtime values as numeric parts.
export default {
  "Will compact before the next step": "Стисну чат перед наступним кроком",
  "Compacting the chat": "Стискаю чат",
  "Compacting…": "Стискаю…",
  "Chat compacted": "Чат стиснуто",
  "Could not compact the chat": "Не вдалося стиснути чат",
  "Compaction stopped. The history is unchanged": "Стискання зупинено, історія не змінилася",
  "Compaction was interrupted. The history is unchanged":
    "Стискання перервалося, історія не змінилася",
  "The chat got too long for the model": "Чат став задовгим для моделі",
  "The agent asked for it": "Так вирішив агент",
  "Focus: {0}": ["Фокус: ", 0],
  "You can still read the messages above. The agent now works from this summary and the latest messages.":
    "Повідомлення вище й далі можна читати. Агент тепер спирається на це зведення та останні повідомлення.",
  "The summary model failed, so a simpler summary was made.":
    "Модель для зведення не відповіла, тому зведення складено простіше.",
  "The chat is still short": "Чат поки що короткий",
  "The summary would not have been shorter": "Зведення не вийшло б коротшим",
  "The model could not write the summary": "Модель не змогла скласти зведення",
  "Summaries failed several times in a row": "Зведення не вдалося кілька разів поспіль",
  "The model's context window is too small": "Вікно контексту моделі замале",
  "A hook blocked it": "Стискання заборонив хук",
  "Older tool output was cut instead of summarized":
    "Замість зведення обрізано старий вивід інструментів",
  "Try again": "Повторити",
  "It compacts on its own when the chat gets too long for the model.":
    "Чат стиснеться сам, коли стане задовгим для моделі.",
} as const;
