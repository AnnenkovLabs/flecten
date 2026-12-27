import { MediaQuery } from "svelte/reactivity";

export const phone = new MediaQuery("(width < 720px)");
/** A screen keyboard has no Shift+Enter, so there Enter makes the new line. */
export const touch = new MediaQuery("(hover: none) and (pointer: coarse)");

export function phoneViewport(node: HTMLElement) {
  const view = window.visualViewport;
  function sync() {
    const zoom = Number(document.documentElement.style.zoom) || 1;
    node.style.height = phone.current && view ? `${view.height / zoom}px` : "";
    node.style.top = phone.current && view ? `${view.offsetTop / zoom}px` : "";
  }
  sync();
  view?.addEventListener("resize", sync);
  view?.addEventListener("scroll", sync);
  return {
    destroy() {
      view?.removeEventListener("resize", sync);
      view?.removeEventListener("scroll", sync);
    },
  };
}

export function swipeClose(node: HTMLElement, close: () => void) {
  let start: Touch | undefined;
  function begin(event: TouchEvent) {
    start = event.touches[0];
  }
  function end(event: TouchEvent) {
    const touch = event.changedTouches[0];
    if (
      start &&
      touch &&
      start.clientX - touch.clientX > Math.max(50, Math.abs(touch.clientY - start.clientY))
    )
      close();
  }
  node.addEventListener("touchstart", begin, { passive: true });
  node.addEventListener("touchend", end);
  return {
    destroy() {
      node.removeEventListener("touchstart", begin);
      node.removeEventListener("touchend", end);
    },
  };
}
