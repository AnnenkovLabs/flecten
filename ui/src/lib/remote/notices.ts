/** Notifications that the person has no more use for. The service worker shows them. */
async function close(match: (notice: Notification) => boolean) {
  if (!("serviceWorker" in navigator)) return;
  const registration = await navigator.serviceWorker.getRegistration();
  for (const notice of (await registration?.getNotifications()) ?? [])
    if (match(notice)) notice.close();
}

/** An approval or a question of a chat was answered, here or on the computer. */
export function answered(session: string, kind: "approval" | "question") {
  return close((notice) => notice.tag === `${session}:${kind}`);
}

/** While a chat is on screen, its notifications have been seen. */
export function watchNotices(session: string | null) {
  if (!session) return;
  const seen = () => {
    if (!document.hidden)
      void close((notice) => new URL(notice.data.url).searchParams.get("session") === session);
  };
  seen();
  document.addEventListener("visibilitychange", seen);
  return () => document.removeEventListener("visibilitychange", seen);
}
