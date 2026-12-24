// Plain interface copy. Keep runtime values as numeric parts.
export default {
  Never: "Ніколи",
  On: "Увімкнений",
  Off: "Вимкнений",
  Keep: "Зберігати",
  Clear: "Очищати",
  "Hide from selection": "Приховати зі списку вибору",
  Capabilities: "Можливості",
  Test: "Перевірка",
  "Tested: {0}": ["Перевірено: ", 0],
  text: "текст",
  tools: "інструменти",
  reasoning: "міркування",
  "not tested": "не перевірено",
  "Testing…": "Перевіряємо…",
  "Text {0}, tools {1}, reasoning {2}.": [
    "Текст ",
    0,
    ", інструменти ",
    1,
    ", міркування ",
    2,
    ".",
  ],
  "Add provider": "Додати провайдера",
  "Choose a service from the catalog or connect your own server.":
    "Виберіть готовий сервіс із каталогу або підключіть власний сервер.",
  "How to add": "Спосіб додавання",
  "From catalog": "Із каталогу",
  "Custom server": "Власний сервер",
  "Search the provider catalog": "Пошук провайдера в каталозі",
  "Loading model catalog…": "Завантаження каталогу моделей…",
  "No results found.": "Нічого не знайдено.",
  "Change your search or switch to the “Custom server” tab.":
    "Змініть запит або перейдіть на вкладку «Власний сервер».",
  "API URL": "Адреса API",
  "Base URL, usually ending in /v1.": "Базова адреса, зазвичай закінчується на /v1.",
  "API key": "Ключ API",
  "optional for a local server": "необов’язково для локального сервера",
  "Scanning API…": "Сканування API…",
  "Connect and find models": "Підключити й знайти моделі",
  "Check connection before adding": "Перевіряти підключення перед додаванням",
  "Turn off if your provider blocks checks. Add models manually after adding the provider.":
    "Вимкніть, якщо провайдер блокує перевірку. Після додавання вкажіть моделі вручну.",
  "Add without checking": "Додати без перевірки",
  "The app will get the model list from the API and fill in context limits and capabilities from the catalog.":
    "Програма отримає список моделей з API та доповнить дані про контекст і можливості з каталогу.",
  "Provider added without checking. Add models manually in the Models tab.":
    "Провайдера додано без перевірки. Вкажіть моделі вручну на вкладці «Моделі».",
  "Auto-filled from the model catalog. Override when a proxy or custom endpoint differs.":
    "Заповнюється з каталогу моделей. Змініть, якщо проксі або власний сервер працює інакше.",
} as const;
