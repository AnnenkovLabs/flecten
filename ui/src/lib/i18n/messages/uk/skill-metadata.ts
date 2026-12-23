export default {
  "Not now": "Не зараз",
  "Help agents find the right skill": "Допоможіть агентам знаходити потрібну навичку",
  "Flecten can describe when each of your skills helps and how it differs from similar ones, so the right one reaches the agent by itself. It usually takes about two minutes.":
    "Flecten опише, коли стане в пригоді кожна ваша навичка і чим вона відрізняється від схожих, щоб потрібна сама потрапляла до агента. Зазвичай це займає близько двох хвилин.",
  "Skills without metadata: {0}. Their text is sent to the model you choose.": [
    "Навичок без метаданих: ",
    0,
    ". Їхній текст буде надіслано вибраній моделі.",
  ],
  "Write metadata": "Написати метадані",
  "Write again": "Написати знову",
  "Writing skill metadata": "Пишемо метадані навичок",
  "You can close this window and keep working.": "Вікно можна закрити й працювати далі.",
  "{0} of {1} skills": ["Навичок: ", 0, " з ", 1, ""],
  "Skill metadata is ready": "Метадані навичок готові",
  "Agents now receive matching skills more accurately. New and edited skills will need metadata too.":
    "Тепер агенти точніше отримують відповідні навички. Новим і зміненим навичкам метадані теж знадобляться.",
  "Some skill metadata was not written": "Частину метаданих навичок не записано",
  "Not written: {0}": ["Не записано: ", 0, ""],
  "Used {0} tokens": ["Витрачено токенів: ", 0, ""],
  "Metadata model": "Модель для метаданих",
  "Skills added to the context": "Навички додано до контексту",
  "Automatic skill selection": "Автоматичний добір навичок",
  "Pick skills in the background": "Добирати навички у фоні",
  "When you send a message, a separate request picks matching skills and adds them to the agent's context. The chat's cache is not affected.":
    "Коли ви надсилаєте повідомлення, окремий запит вибирає відповідні навички й додає їх до контексту агента. Кеш чату не страждає.",
  "Skill selection model": "Модель добору навичок",
  "Use the fast chat model": "Швидка модель чату",
  "Skill metadata": "Метадані навичок",
  "Ready: {0}. Without metadata: {1}. Agents see when to use a skill instead of its description; skill files do not change.":
    [
      "Готово: ",
      0,
      ". Без метаданих: ",
      1,
      ". Замість опису навички агент бачить, коли її використовувати. Самі файли не змінюються.",
    ],
} as const;
