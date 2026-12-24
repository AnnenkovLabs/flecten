// Plain interface copy. Keep runtime values as numeric parts.
export default {
  "Speech recognition provider": "Провайдер распознавания",
  "Audio is sent to the selected provider.":
    "Требуется совместимый с OpenAI эндпоинт /audio/transcriptions.",
  "Current provider": "Текущий провайдер",
  "Speech recognition model": "Модель распознавания",
  "Speech language": "Язык речи",
  "On this computer": "На этом компьютере",
  "{0}: from your system and keyboard layouts": [0, ": по языку системы и раскладкам клавиатуры"],
  "Flecten will check this computer and recommend a model. The recognition engine takes about 23 MB.":
    "Flecten проверит этот компьютер и посоветует модель. Движок распознавания занимает около 23 МБ.",
  "Pick a model": "Подобрать модель",
  "Recommended model": "Рекомендуем",
  "{0}% errors in your languages": [0, "% ошибок на ваших языках"],
  "Errors: share of wrong words on the public FLEURS recordings.":
    "Ошибки: доля неверных слов на открытых записях FLEURS.",
  "Doesn't know: {0}": ["Не знает: ", 0],
  "Slow on this computer": "Медленно на этом компьютере",
  "Not enough memory": "Не хватает памяти",
  Download: "Скачать",
  "Download {0}": ["Скачать ", 0],
  Downloaded: "Скачана",
  "Download paused. It continues from the same place.":
    "Загрузка приостановлена. Она продолжится с того же места.",
  "Preparing the model…": "Подготовка модели…",
  "Installing the engine…": "Установка движка…",
  "Checking this computer…": "Проверка компьютера…",
  "Could not get the engine status.": "Не удалось проверить состояние движка.",
  "Could not set up the local engine.": "Не удалось подготовить локальный движок.",
  "Choose folders to load skills from. Your selection is saved in the current configuration.":
    "Искать пакеты SKILL.md в выбранных каталогах.",
  "Takes effect after saving, with no restart needed. Active tasks use the new set on their next run.":
    "Применяется со следующего запуска после сохранения.",
  "All sources are disabled. No skills will be loaded after saving.":
    "Все источники отключены. После сохранения навыки загружаться не будут.",
  "The saved set of skills is shown below. Save your changes to update the list.":
    "Ниже показан сохранённый набор навыков. Сохраните изменения, чтобы обновить список.",
  "Loaded skills": "Загруженные навыки",
  "Reload skills": "Перезагрузить навыки",
  "Source: {0}. Trust: {1}.": ["Источник: ", 0, ". Доверие: ", 1, "."],
  "Trust skill": "Доверять навыку",
  "Allow instructions to be loaded. Tool restrictions still apply.":
    "Разрешить загрузку инструкций. Ограничения инструментов сохраняются.",
  "Trust skill {0}": ["Доверять навыку ", 0],
  "No additional files.": "Дополнительных файлов нет.",
  " (showing the start of the file)": " (показано начало файла)",
  "Close preview": "Закрыть просмотр",
  "No skills.": "Навыков нет.",
  "Skill issues: {0}": ["Проблемы с навыками: ", 0],
  "Request from server {0}": ["Запрос сервера ", 0],
  "Authorization for {0}": ["Авторизация ", 0],
  "The server is asking to open a page. Check the address before opening it.":
    "Сервер просит открыть страницу. Проверьте адрес перед переходом.",
  "Open page": "Открыть страницу",
  Select: "Выберите",
  "Allow MCP server authorization in the browser?": "Разрешить авторизацию MCP-сервера в браузере?",
  "Requested permissions: {0}. Tokens will be saved in secure storage.": [
    "Запрошенные права: ",
    0,
    ". Токены сохранятся в защищённом хранилище.",
  ],
  Send: "Отправить",
  "Allow and open": "Разрешить и открыть",
  "Arguments, one per line": "Аргументы, по одному в строке",
  Disabled: "Отключён",
  "Not connected": "Не подключён",
  Authorization: "Авторизация",
  "No entries.": "Записей нет.",
  "Add server": "Добавить сервер",
  "Attach resource: {0}": ["Прикрепить ресурс: ", 0],
  "Prompt: {0}": ["Промпт: ", 0],
  "Add to message": "Добавить в сообщение",
  "Context added to the message draft. Close settings to review and send it.":
    "Контекст добавлен в черновик сообщения. Закройте настройки, чтобы проверить и отправить сообщение.",
  Tool: "Инструмент",
} as const;
