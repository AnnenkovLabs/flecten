/** Calls `open` after a touch rests on the node for about half a second. */
export function longPress(node: HTMLElement, open: () => void) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let fired = false;
  let x = 0;
  let y = 0;
  const cancel = () => clearTimeout(timer);
  const down = (e: PointerEvent) => {
    if (e.pointerType !== "touch") return;
    fired = false;
    x = e.clientX;
    y = e.clientY;
    timer = setTimeout(() => {
      fired = true;
      open();
    }, 450);
  };
  const move = (e: PointerEvent) => {
    if (Math.hypot(e.clientX - x, e.clientY - y) > 8) cancel();
  };
  const menu = (e: Event) => {
    if (fired) e.preventDefault();
  };
  node.addEventListener("pointerdown", down);
  node.addEventListener("pointermove", move);
  node.addEventListener("pointerup", cancel);
  node.addEventListener("pointercancel", cancel);
  node.addEventListener("contextmenu", menu);
  return {
    destroy() {
      cancel();
      node.removeEventListener("pointerdown", down);
      node.removeEventListener("pointermove", move);
      node.removeEventListener("pointerup", cancel);
      node.removeEventListener("pointercancel", cancel);
      node.removeEventListener("contextmenu", menu);
    },
  };
}

/** Keeps a scroller at its end while its content or size grows, until the person scrolls up. */
export function stickToEnd(node: HTMLElement) {
  let following = true;
  const end = () => {
    if (following) node.scrollTop = node.scrollHeight;
  };
  const scroll = () => {
    following = node.scrollHeight - node.scrollTop - node.clientHeight < 72;
  };
  const observer = new ResizeObserver(end);
  observer.observe(node);
  if (node.firstElementChild) observer.observe(node.firstElementChild);
  node.addEventListener("scroll", scroll, { passive: true });
  end();
  return {
    destroy() {
      observer.disconnect();
      node.removeEventListener("scroll", scroll);
    },
  };
}
