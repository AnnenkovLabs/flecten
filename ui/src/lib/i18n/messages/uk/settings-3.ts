// Plain interface copy. Keep runtime values as numeric parts.
export default {
  "Speech recognition provider": "Провайдер розпізнавання",
  "Audio is sent to the selected provider.":
    "Потрібен сумісний з OpenAI ендпоінт /audio/transcriptions.",
  "Current provider": "Поточний провайдер",
  "Speech recognition model": "Модель розпізнавання",
  "Speech language": "Мова мовлення",
  Russian: "Російська",
  Ukrainian: "Українська",
  "Installing the engine and downloading the model. This may take a few minutes…":
    "Встановлюємо рушій і завантажуємо модель. Це може тривати кілька хвилин…",
  "Checking the local installation…": "Перевіряємо локальне встановлення…",
  "Could not get the engine status.": "Не вдалося отримати стан рушія.",
  "Could not set up the local engine.": "Не вдалося підготувати локальний рушій.",
  "Installation canceled. Downloaded models are kept.":
    "Встановлення скасовано. Завантажені моделі зберігаються.",
  "Local model": "Локальна модель",
  "Local faster-whisper model": "Локальна модель faster-whisper",
  Processing: "Обчислення",
  "Speech recognition processing": "Обчислення для розпізнавання",
  CPU: "Процесор",
  "NVIDIA GPU": "Відеокарта NVIDIA",
  "Vosk language and model": "Мова та модель Vosk",
  "Local Vosk model": "Локальна модель Vosk",
  "After installation, audio is processed on this computer.":
    "Після встановлення працює офлайн; звук не залишає комп’ютер.",
  "Check installation": "Перевірити встановлення",
  "Install engine and model": "Встановити рушій і модель",
  "NVIDIA requires CUDA 12 and cuDNN 9.": "Для NVIDIA потрібні CUDA 12 і cuDNN 9.",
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
