export default {
  "Not now": "Не сейчас",
  "Help agents find the right skill": "Помогите агентам находить нужный навык",
  "Flecten can describe when each of your skills helps and how it differs from similar ones, so the right one reaches the agent by itself. It usually takes about two minutes.":
    "Flecten опишет, когда пригодится каждый ваш навык и чем он отличается от похожих, чтобы нужный сам попадал к агенту. Обычно это занимает около двух минут.",
  "Skills without metadata: {0}. Their text is sent to the model you choose.": [
    "Навыков без метаданных: ",
    0,
    ". Их текст отправится выбранной модели.",
  ],
  "Write metadata": "Написать метаданные",
  "Write again": "Написать заново",
  "Writing skill metadata": "Пишем метаданные навыков",
  "You can close this window and keep working.": "Окно можно закрыть и работать дальше.",
  "{0} of {1} skills": ["Навыков: ", 0, " из ", 1, ""],
  "Skill metadata is ready": "Метаданные навыков готовы",
  "Agents now receive matching skills more accurately. New and edited skills will need metadata too.":
    "Теперь агенты точнее получают подходящие навыки. Новым и изменённым навыкам метаданные тоже понадобятся.",
  "Some skill metadata was not written": "Часть метаданных навыков не записана",
  "Not written: {0}": ["Не записано: ", 0, ""],
  "Used {0} tokens": ["Потрачено токенов: ", 0, ""],
  "Metadata model": "Модель для метаданных",
  "Skills added to the context": "Навыки добавлены в контекст",
  "Automatic skill selection": "Автоматический подбор навыков",
  "Pick skills in the background": "Подбирать навыки в фоне",
  "When you send a message, a separate request picks matching skills and adds them to the agent's context. The chat's cache is not affected.":
    "Когда вы отправляете сообщение, отдельный запрос выбирает подходящие навыки и добавляет их в контекст агента. Кэш чата не страдает.",
  "Skill selection model": "Модель подбора навыков",
  "Use the fast chat model": "Быстрая модель чата",
  "Skill metadata": "Метаданные навыков",
  "Ready: {0}. Without metadata: {1}. Agents see when to use a skill instead of its description; skill files do not change.":
    [
      "Готово: ",
      0,
      ". Без метаданных: ",
      1,
      ". Вместо описания навыка агент видит, когда его использовать. Сами файлы не меняются.",
    ],
} as const;
