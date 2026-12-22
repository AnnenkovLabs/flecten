// Compaction row and context meter. Keep runtime values as numeric parts.
export default {
  "Will compact before the next step": "Сожму чат перед следующим шагом",
  "Compacting the chat": "Сжимаю чат",
  "Compacting…": "Сжимаю…",
  "Chat compacted": "Чат сжат",
  "Could not compact the chat": "Не удалось сжать чат",
  "Compaction stopped. The history is unchanged": "Сжатие остановлено, история не изменилась",
  "Compaction was interrupted. The history is unchanged":
    "Сжатие прервалось, история не изменилась",
  "The chat got too long for the model": "Чат стал слишком длинным для модели",
  "The agent asked for it": "Так решил агент",
  "Focus: {0}": ["Фокус: ", 0],
  "You can still read the messages above. The agent now works from this summary and the latest messages.":
    "Сообщения выше по-прежнему можно читать. Агент теперь опирается на эту сводку и последние сообщения.",
  "The summary model failed, so a simpler summary was made.":
    "Модель для сводки не ответила, поэтому сводка составлена проще.",
  "The chat is still short": "Чат пока короткий",
  "The summary would not have been shorter": "Сводка не получилась бы короче",
  "The model could not write the summary": "Модель не смогла составить сводку",
  "Summaries failed several times in a row": "Сводка не удалась несколько раз подряд",
  "The model's context window is too small": "Окно контекста модели слишком мало",
  "A hook blocked it": "Сжатие запретил хук",
  "Older tool output was cut instead of summarized":
    "Вместо сводки обрезан старый вывод инструментов",
  "Try again": "Повторить",
  "It compacts on its own when the chat gets too long for the model.":
    "Чат сожмётся сам, когда станет слишком длинным для модели.",
} as const;
