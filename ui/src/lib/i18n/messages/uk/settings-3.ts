// Plain interface copy. Keep runtime values as numeric parts.
export default {
  "Speech recognition provider": "Провайдер розпізнавання",
  "Audio is sent to the selected provider.":
    "Потрібен сумісний з OpenAI ендпоінт /audio/transcriptions.",
  "Current provider": "Поточний провайдер",
  "Speech recognition model": "Модель розпізнавання",
  "Speech language": "Мова мовлення",
  "On this computer": "На цьому комп’ютері",
  "{0}: from your system and keyboard layouts": [0, ": за мовою системи та розкладками клавіатури"],
  "Flecten will check this computer and recommend a model. The recognition engine takes about 23 MB.":
    "Flecten перевірить цей комп’ютер і порадить модель. Рушій розпізнавання займає близько 23 МБ.",
  "Pick a model": "Підібрати модель",
  "Recommended model": "Радимо",
  "{0}% errors in your languages": [0, "% помилок вашими мовами"],
  "Errors: share of wrong words on the public FLEURS recordings.":
    "Помилки: частка неправильних слів на відкритих записах FLEURS.",
  "Doesn't know: {0}": ["Не знає: ", 0],
  "Slow on this computer": "Повільно на цьому комп’ютері",
  "Not enough memory": "Бракує пам’яті",
  Download: "Завантажити",
  "Download {0}": ["Завантажити ", 0],
  Downloaded: "Завантажена",
  "Download paused. It continues from the same place.":
    "Завантаження призупинено. Воно продовжиться з того самого місця.",
  "Preparing the model…": "Підготовка моделі…",
  "Installing the engine…": "Встановлення рушія…",
  "Checking this computer…": "Перевірка комп’ютера…",
  "Could not get the engine status.": "Не вдалося отримати стан рушія.",
  "Could not set up the local engine.": "Не вдалося підготувати локальний рушій.",
  "Choose folders to load skills from. Your selection is saved in the current configuration.":
    "Шукати пакети SKILL.md у вибраних каталогах.",
  "Takes effect after saving, with no restart needed. Active tasks use the new set on their next run.":
    "Застосовується з наступного запуску після збереження.",
  "All sources are disabled. No skills will be loaded after saving.":
    "Усі джерела вимкнено. Після збереження навички не завантажуватимуться.",
  "The saved set of skills is shown below. Save your changes to update the list.":
    "Нижче показано збережений набір навичок. Збережіть зміни, щоб оновити список.",
  "Loaded skills": "Завантажені навички",
  "Reload skills": "Завантажити навички заново",
  "Source: {0}. Trust: {1}.": ["Джерело: ", 0, ". Довіра: ", 1, "."],
  "Trust skill": "Довіряти навичці",
  "Allow instructions to be loaded. Tool restrictions still apply.":
    "Дозволити завантаження інструкцій. Обмеження інструментів зберігаються.",
  "Trust skill {0}": ["Довіряти навичці ", 0],
  "No additional files.": "Додаткових файлів немає.",
  " (showing the start of the file)": " (показано початок файлу)",
  "Close preview": "Закрити перегляд",
  "No skills.": "Навичок немає.",
  "Skill issues: {0}": ["Проблеми з навичками: ", 0],
  "Request from server {0}": ["Запит сервера ", 0],
  "Authorization for {0}": ["Авторизація ", 0],
  "The server is asking to open a page. Check the address before opening it.":
    "Сервер просить відкрити сторінку. Перевірте адресу перед переходом.",
  "Open page": "Відкрити сторінку",
  Select: "Виберіть",
  "Allow MCP server authorization in the browser?": "Дозволити авторизацію MCP-сервера в браузері?",
  "Requested permissions: {0}. Tokens will be saved in secure storage.": [
    "Запитані дозволи: ",
    0,
    ". Токени збережуться в захищеному сховищі.",
  ],
  Send: "Надіслати",
  "Allow and open": "Дозволити й відкрити",
  "Arguments, one per line": "Аргументи, по одному в рядку",
  Disabled: "Вимкнено",
  "Not connected": "Не підключено",
  Authorization: "Авторизація",
  "No entries.": "Записів немає.",
  "Add server": "Додати сервер",
  "Attach resource: {0}": ["Додати ресурс: ", 0],
  "Prompt: {0}": ["Промпт: ", 0],
  "Add to message": "Додати до повідомлення",
  "Context added to the message draft. Close settings to review and send it.":
    "Контекст додано до чернетки повідомлення. Закрийте налаштування, щоб перевірити та надіслати повідомлення.",
  Tool: "Інструмент",
} as const;
