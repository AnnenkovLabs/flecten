/**
 * A row of tabs that scrolls: the wheel moves it sideways, and only the side where more is hidden
 * fades. The CSS of the row reads `--fade-start` and `--fade-end` in its mask.
 */
export function tabStrip(node: HTMLElement): { destroy(): void } {
  const paint = (): void => {
    const hidden = node.scrollWidth - node.clientWidth;
    node.style.setProperty("--fade-start", node.scrollLeft > 1 ? "28px" : "0px");
    node.style.setProperty("--fade-end", node.scrollLeft < hidden - 1 ? "28px" : "0px");
  };
  const wheel = (event: WheelEvent): void => {
    if (event.ctrlKey || Math.abs(event.deltaX) >= Math.abs(event.deltaY)) return;
    if (node.scrollWidth <= node.clientWidth) return;
    node.scrollLeft += event.deltaY;
    event.preventDefault();
  };
  const resized = new ResizeObserver(paint);
  resized.observe(node);
  const changed = new MutationObserver(paint);
  changed.observe(node, { subtree: true, childList: true, characterData: true });
  node.addEventListener("scroll", paint, { passive: true });
  node.addEventListener("wheel", wheel, { passive: false });
  return {
    destroy() {
      resized.disconnect();
      changed.disconnect();
      node.removeEventListener("scroll", paint);
      node.removeEventListener("wheel", wheel);
    },
  };
}
