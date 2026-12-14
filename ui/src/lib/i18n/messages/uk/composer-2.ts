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
} as const;
