export default {
  "Module request queue is full. Wait for a pending request to finish.":
    "Очередь запросов модуля заполнена. Дождитесь завершения текущего запроса.",
  "Project service": "Сервис проекта",
  "Native module code runs with the permissions of the agent process.":
    "Нативный код модуля работает с правами процесса агента.",
  "Project services start when this module and project are trusted.":
    "Сервисы проекта запускаются после доверия модулю и проекту.",
  "Session services start when the agent activates this module.":
    "Сервисы чата запускаются, когда агент активирует модуль.",
  "Use module interface": "Использовать интерфейс модуля",
  "Stop using module interface": "Отключить интерфейс модуля",
  "Native interface restored. Press Ctrl+Shift+F12 to resume module interfaces.":
    "Штатный интерфейс возвращён. Нажмите Ctrl+Shift+F12, чтобы возобновить интерфейсы модулей.",
  "Module interfaces resumed.": "Интерфейсы модулей возобновлены.",
  "Interface changes can replace the entire app. Ctrl+Shift+F12 restores the native interface.":
    "Модуль может заменить весь интерфейс приложения. Ctrl+Shift+F12 возвращает штатный интерфейс.",

  Modules: "Модули",
  "Module folder": "Папка модуля",
  "On demand": "По запросу",
  "Could not load modules": "Не удалось загрузить модули",
  "Could not update module": "Не удалось обновить модуль",
  "Could not load module surface": "Не удалось открыть интерфейс модуля",
  "Loading module surface…": "Загрузка интерфейса модуля…",
  "The agent activates tools, instructions, hooks and workspace surfaces for the current task. Other modules stay out of context.":
    "Агент подключает инструменты, инструкции, хуки и рабочие интерфейсы для текущей задачи. Остальные модули не занимают контекст.",
  "Add a package containing .flecten-module/module.json, then review and trust its version.":
    "Добавьте пакет с .flecten-module/module.json, затем проверьте содержимое и подтвердите доверие к версии.",
  "Reload local changes automatically": "Автоматически загружать локальные изменения",
  "Development reload trusts future edits in this folder. Active chats apply them between agent turns.":
    "В режиме разработки доверие распространяется на будущие изменения в этой папке. Активные чаты применяют их между ходами агента.",
  "No modules installed. Add a module folder to get started.":
    "Модули ещё не установлены. Добавьте папку модуля.",
  "Module installed. Turn it on to activate.":
    "Модуль установлен. Включите его, чтобы активировать.",
  "Drop a local module folder from your computer.":
    "Перетащите локальную папку модуля с компьютера.",
  "Install a custom module": "Установить свой модуль",
  "Drop module folder to install": "Отпустите папку модуля для установки",
  "Choose a folder containing .flecten-module/module.json, or drop it here. New modules start turned off.":
    "Выберите папку с .flecten-module/module.json или перетащите её сюда. Новые модули устанавливаются выключенными.",
  "Choose folder": "Выбрать папку",
  "Or enter a folder path": "Или указать путь вручную",
  Install: "Установить",
  "Enable module {0}": ["Включить модуль ", 0],
  "Open folder": "Открыть папку",
  "Installing copies the package into this project in the off state. Turn it on whenever you are ready.":
    "Установка скопирует пакет в проект в выключенном состоянии. Включите его, когда будете готовы.",
  "Missing dependencies from this catalog are installed together.":
    "Недостающие зависимости из этого каталога установятся вместе с модулем.",
} as const;
