/** System notifications an agent asks for. Clicking one returns to the chat it came from. */
export function notifications({ Notification, open }) {
  // Electron drops the click handler of a notification that is garbage collected.
  const shown = new Set();
  return ({ title, body, sessionId }, place) => {
    if (typeof title !== "string" || typeof body !== "string" || typeof sessionId !== "string") {
      throw new Error("Invalid notification");
    }
    if (!Notification.isSupported()) throw new Error("This system does not show notifications.");
    const notification = new Notification({ title: title.slice(0, 120), body: body.slice(0, 200) });
    shown.add(notification);
    notification.once("click", () => {
      shown.delete(notification);
      open(sessionId, place);
    });
    notification.once("close", () => shown.delete(notification));
    notification.show();
  };
}
