// Plain interface copy. Keep runtime values as numeric parts.
export default {
  "Could not save your draft. Keep this window open and free up storage, then try again.":
    "Не вдалося зберегти чернетку. Залиште вікно відкритим, звільніть місце й спробуйте знову.",
  "Stop voice input": "Зупинити голосове введення",
  "Agent actions": "Дії агента",
  "Waiting for the current step to finish. Click again to stop immediately":
    "Очікування завершення поточного кроку. Натисніть ще раз, щоб перервати негайно",
  "Stop after the current response or command": "Зупинити після поточної відповіді або команди",
  "Queue: send when the current run finishes":
    "У чергу: надіслати після завершення поточного запуску",
  "Guide now: send at the next safe point":
    "Скерувати: передати після поточного виклику без зупинки",
  "Stopping after the current step. Click again to stop it immediately.":
    "Зупинка після поточного кроку. Повторне натискання перерве його негайно.",
  "Message is too long (maximum {0} characters).": [
    "Повідомлення занадто довге (максимум ",
    0,
    " символів).",
  ],
  "Too many image references. Keep at most {0} in this message.": [
    "Забагато посилань на зображення. Залиште в повідомленні не більше ",
    0,
    ".",
  ],
  "Invalid image reference. Remove it and attach the image again.":
    "Хибне посилання на зображення. Видаліть його й прикріпіть зображення ще раз.",
  "Clipboard image format is not supported.": "Формат зображення з буфера обміну не підтримується.",
  Difficulty: "Складність",
  "The usual way of working": "Звичайний режим роботи",
  "Digs down to the real cause and fixes it there":
    "Докопується до справжньої причини й виправляє саме її",
  "Shortest path to a correct result, no extra steps":
    "Найкоротший шлях до правильного результату без зайвих кроків",
  "Adds its own small touches that make the result feel polished":
    "Сам вигадує дрібниці, з якими річ здається доведеною до ладу",
  "Builds it, then tries hard to break it and fixes what fails":
    "Робить, потім усерйоз намагається зламати й лагодить те, що не витримало",
  "Keeps going while the result can still get noticeably better":
    "Працює, доки результат можна зробити помітно кращим",
  "{0} tokens": [0, " токенів"],
  "Time and spend so far": "Скільки вже минуло й витрачено",
  "Fresh look": "Свіжий погляд",
  "A fresh look found the result unfinished": "Свіжий погляд вважає, що роботу не завершено",
  "The fresh look did not take place": "Свіжий погляд не відбувся",
  "The recording is kept.": "Запис збережено.",
  "Discard recording": "Видалити запис",
} as const;
