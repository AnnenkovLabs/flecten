// Plain interface copy. Keep runtime values as numeric parts.
export default {
  Never: "Никогда",
  On: "Включён",
  Off: "Выключен",
  Keep: "Сохранять",
  Clear: "Очищать",
  "Hide from selection": "Скрыть из списка выбора",
  Capabilities: "Возможности",
  Test: "Проверка",
  "Tested: {0}": ["Проверено: ", 0],
  text: "текст",
  tools: "инструменты",
  reasoning: "рассуждения",
  "not tested": "не проверено",
  "Testing…": "Проверка…",
  "Text {0}, tools {1}, reasoning {2}.": [
    "Текст ",
    0,
    ", инструменты ",
    1,
    ", рассуждения ",
    2,
    ".",
  ],
  "Add provider": "Добавить провайдера",
  "Choose a service from the catalog or connect your own server.":
    "Выберите сервис из каталога или подключите свой сервер.",
  "How to add": "Способ добавления",
  "From catalog": "Из каталога",
  "Custom server": "Свой сервер",
  "Search the provider catalog": "Поиск провайдера в каталоге",
  "Loading model catalog…": "Загрузка каталога моделей…",
  "No results found.": "Ничего не найдено.",
  "Change your search or switch to the “Custom server” tab.":
    "Измените запрос или перейдите на вкладку «Свой сервер».",
  "API URL": "Адрес API",
  "Base URL, usually ending in /v1.": "Базовый адрес, обычно заканчивается на /v1.",
  "API key": "Ключ API",
  "optional for a local server": "необязательно для локального сервера",
  "Scanning API…": "Проверяю API…",
  "Connect and find models": "Подключить и найти модели",
  "Check connection before adding": "Проверять подключение перед добавлением",
  "Turn off if your provider blocks checks. Add models manually after adding the provider.":
    "Отключите, если провайдер блокирует проверку. После добавления укажите модели вручную.",
  "Add without checking": "Добавить без проверки",
  "The app will get the model list from the API and fill in context limits and capabilities from the catalog.":
    "Приложение получит список моделей через API и добавит из каталога сведения о размере контекста и возможностях.",
  "Provider added without checking. Add models manually in the Models tab.":
    "Провайдер добавлен без проверки. Укажите модели вручную на вкладке «Модели».",
  "Auto-filled from the model catalog. Override when a proxy or custom endpoint differs.":
    "Заполняется из каталога моделей. Измените, если прокси или свой сервер работает иначе.",
} as const;
