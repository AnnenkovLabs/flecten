const messages = {
  en: ["Needs your approval in ", "Has a question in ", "Finished in ", "Stopped with an error in "],
  ru: ["Нужно ваше одобрение в проекте ", "Есть вопрос по проекту ", "Задача завершена в проекте ", "Работа остановлена из-за ошибки в проекте "],
  uk: ["Потрібне ваше схвалення в проєкті ", "Є запитання щодо проєкту ", "Завдання завершено в проєкті ", "Роботу зупинено через помилку в проєкті "],
  es: ["Necesita tu aprobación en ", "Tiene una pregunta en ", "Ha terminado en ", "Se detuvo por un error en "],
  pt: ["Precisa da sua aprovação em ", "Tem uma pergunta em ", "Concluiu em ", "Parou com um erro em "],
  ja: ["承認が必要です · ", "質問があります · ", "完了しました · ", "エラーで停止しました · "],
  zh: ["需要你的批准 · ", "有问题需要你回答 · ", "已完成 · ", "因错误停止 · "],
};

function payload(data) {
  const { kind, chat, project, url } = data.json();
  const index = ["approval", "question", "done", "failed"].indexOf(kind);
  const label = value => typeof value === "string" && value.length <= 120;
  if ((index < 0 && kind !== "message") || !label(chat) || !label(project) || typeof url !== "string") return;
  const target = new URL(url, self.location.origin);
  if (target.origin !== self.location.origin) return;
  target.searchParams.set("chat", chat);
  const table = messages[navigator.language.split("-")[0]] ?? messages.en;
  return { title: chat, body: kind === "message" ? project : table[index] + project, tag: url + kind, url: target.href };
}

self.addEventListener("push", event => {
  let message;
  try { message = payload(event.data); } catch { /* Even malformed pushes must be visible. */ }
  const { title, body, tag, url } = message ?? { title: "Flecten", url: self.location.origin };
  event.waitUntil(self.registration.showNotification(title, {
    body, tag, data: url, icon: "/icon-192.png",
  }));
});

self.addEventListener("notificationclick", event => {
  event.notification.close();
  const url = event.notification.data;
  event.waitUntil((async () => {
    const windows = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
    const client = windows.find(item => new URL(item.url).origin === self.location.origin);
    if (!client) return self.clients.openWindow(url);
    await client.focus();
    await client.navigate(url);
  })());
});
