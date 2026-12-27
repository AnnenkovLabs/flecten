// Plain interface copy. Keep runtime values as numeric parts.
export default {
  "Could not save your draft. Keep this window open and free up storage, then try again.":
    "Не удалось сохранить черновик. Оставьте окно открытым, освободите место и попробуйте снова.",
  "Stop voice input": "Остановить голосовой ввод",
  "Agent actions": "Действия агента",
  "Waiting for the current step to finish. Click again to stop immediately":
    "Жду завершения текущего шага. Нажмите ещё раз, чтобы прервать немедленно",
  "Stop after the current response or command": "Остановить после текущего ответа или команды",
  "Queue: send when the current run finishes":
    "В очередь: отправить после завершения текущего прогона",
  "Guide now: send at the next safe point":
    "Направить: передать после текущего вызова без остановки",
  "Stopping after the current step. Click again to stop it immediately.":
    "Выполнение остановится после текущего шага. Повторное нажатие прервёт его немедленно.",
  "Message is too long (maximum {0} characters).": [
    "Сообщение слишком длинное (максимум ",
    0,
    " символов).",
  ],
  "Too many image references. Keep at most {0} in this message.": [
    "Слишком много ссылок на изображения. Оставьте в сообщении не больше ",
    0,
    ".",
  ],
  "Invalid image reference. Remove it and attach the image again.":
    "Неверная ссылка на изображение. Удалите её и прикрепите изображение заново.",
  "Clipboard image format is not supported.":
    "Формат изображения из буфера обмена не поддерживается.",
  Difficulty: "Сложность",
  "The usual way of working": "Обычный режим работы",
  "Digs down to the real cause and fixes it there":
    "Докапывается до настоящей причины и чинит именно её",
  "Shortest path to a correct result, no extra steps":
    "Кратчайший путь к верному результату без лишних шагов",
  "Adds its own small touches that make the result feel polished":
    "Сам придумывает мелочи, от которых вещь кажется доведённой до ума",
  "Builds it, then tries hard to break it and fixes what fails":
    "Делает, потом всерьёз пытается сломать и чинит то, что не выдержало",
  "Keeps going while the result can still get noticeably better":
    "Работает, пока результат можно сделать заметно лучше",
  "{0} tokens": [0, " токенов"],
  "Time and spend so far": "Сколько уже прошло и потрачено",
  "Fresh look": "Свежий взгляд",
  "A fresh look found the result unfinished": "Свежий взгляд считает, что работа не закончена",
  "The fresh look did not take place": "Свежий взгляд не состоялся",
  "The recording is kept.": "Запись сохранена.",
  "Discard recording": "Удалить запись",
} as const;
