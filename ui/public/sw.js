const messages = {
  en: ["Needs your approval in ", "Has a question in ", "Finished in ", "Stopped with an error in ", "Allow once", "Deny"],
  ru: ["Нужно ваше одобрение в проекте ", "Есть вопрос по проекту ", "Задача завершена в проекте ", "Работа остановлена из-за ошибки в проекте ", "Разрешить один раз", "Отклонить"],
  uk: ["Потрібне ваше схвалення в проєкті ", "Є запитання щодо проєкту ", "Завдання завершено в проєкті ", "Роботу зупинено через помилку в проєкті ", "Дозволити один раз", "Відхилити"],
  es: ["Necesita tu aprobación en ", "Tiene una pregunta en ", "Ha terminado en ", "Se detuvo por un error en ", "Permitir una vez", "Rechazar"],
  pt: ["Precisa da sua aprovação em ", "Tem uma pergunta em ", "Concluiu em ", "Parou com um erro em ", "Permitir uma vez", "Negar"],
  ja: ["承認が必要です · ", "質問があります · ", "完了しました · ", "エラーで停止しました · ", "一度だけ許可", "拒否"],
  zh: ["需要你的批准 · ", "有问题需要你回答 · ", "已完成 · ", "因错误停止 · ", "允许一次", "拒绝"],
};

function payload(data) {
  const { kind, chat, project, text, url, approval } = data.json();
  const index = ["approval", "question", "done", "failed"].indexOf(kind);
  const label = value => typeof value === "string" && value.length <= 120;
  // An agent's own note carries its words; a line's message stays private on the lock screen.
  const note = kind === "notify" && typeof text === "string" && text.length <= 200;
  if ((index < 0 && kind !== "message" && !note) || !label(chat) || !label(project) || typeof url !== "string") return;
  const target = new URL(url, self.location.origin);
  if (target.origin !== self.location.origin) return;
  target.searchParams.set("chat", chat);
  const table = messages[navigator.language.split("-")[0]] ?? messages.en;
  // One notice per chat and kind: a second one for the same chat replaces the first silently.
  const session = target.searchParams.get("session");
  const answer = kind === "approval" && typeof approval === "string" && session
    ? {
        approvalId: approval,
        sessionId: session,
        project: target.searchParams.get("project"),
        computer: target.searchParams.get("computer") ?? undefined,
      }
    : undefined;
  return {
    title: chat,
    body: note ? text : kind === "message" ? project : table[index] + project,
    tag: `${session ?? url}:${kind}`,
    data: { url: target.href, answer },
    actions: answer ? [{ action: "allow", title: table[4] }, { action: "deny", title: table[5] }] : [],
  };
}

// The page that was open when the script arrived is otherwise out of reach of `navigate`.
self.addEventListener("activate", event => event.waitUntil(self.clients.claim()));

self.addEventListener("push", event => {
  let message;
  try { message = payload(event.data); } catch { /* Even malformed pushes must be visible. */ }
  const { title, ...options } = message ?? { title: "Flecten", data: { url: self.location.origin } };
  event.waitUntil(self.registration.showNotification(title, { ...options, icon: "/icon-192.png" }));
});

/** True once the daemon took the answer; otherwise the chat is opened instead. */
async function answered(answer, allow) {
  try {
    const response = await fetch("/api/answer", {
      method: "POST",
      credentials: "same-origin",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ ...answer, allow }),
      signal: AbortSignal.timeout(45000),
    });
    return response.ok;
  } catch {
    return false;
  }
}

self.addEventListener("notificationclick", event => {
  event.notification.close();
  const { url, answer } = event.notification.data;
  event.waitUntil((async () => {
    if (answer && (event.action === "allow" || event.action === "deny")
      && await answered(answer, event.action === "allow")) return;
    const windows = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
    const client = windows.find(item => new URL(item.url).origin === self.location.origin);
    if (!client) return self.clients.openWindow(url);
    await client.focus();
    await client.navigate(url);
  })());
});
