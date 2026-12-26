// Runs where the runtime's binding is (Camoufox keeps it in a world the page cannot see) and
// passes the page script's messages on. Events with text are visible from both worlds; they go
// through the window, which a frame keeps when its first document replaces about:blank.
(name) => {
  const send = globalThis[name];
  delete globalThis[name];
  if (!send) return;
  globalThis.addEventListener(`${name}:ask`, async ({ detail }) => {
    const message = JSON.parse(detail);
    const answer = await send(message);
    if (!message.id) return;
    const text = JSON.stringify({ ...answer, id: message.id });
    globalThis.dispatchEvent(new CustomEvent(`${name}:answer`, { detail: text }));
  });
};
