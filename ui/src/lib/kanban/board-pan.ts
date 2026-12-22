const INTERACTIVE_SELECTOR =
  "button, input, textarea, select, a, [contenteditable='true'], .kb-card";

function isInteractiveTarget(target: EventTarget | null): boolean {
  return target instanceof Element && Boolean(target.closest(INTERACTIVE_SELECTOR));
}

function canColumnScrollVertically(target: EventTarget | null, deltaY: number): boolean {
  if (!(target instanceof Element)) return false;
  const list = target.closest<HTMLElement>(".kb-col-list");
  if (!list) return false;
  if (list.scrollHeight <= list.clientHeight + 1) return false;
  if (deltaY < 0) return list.scrollTop > 0;
  if (deltaY > 0) return list.scrollTop + list.clientHeight < list.scrollHeight - 1;
  return false;
}

/**
 * Svelte action adding native mouse horizontal navigation to the Kanban board:
 * - Left-click drag on empty board space / column headers / lanes
 * - Middle-click drag anywhere on the board
 * - Vertical mouse wheel glides horizontally when the hovered column isn't scrolling vertically
 */
export function boardPan(node: HTMLElement): { destroy: () => void } {
  let active = false;
  let pointerId = -1;
  let startX = 0;
  let startScroll = 0;

  function onPointerDown(event: PointerEvent): void {
    if (window.innerWidth < 720) return;
    if (node.scrollWidth <= node.clientWidth + 1) return;
    const isMiddle = event.button === 1;
    const isLeftBackground = event.button === 0 && !isInteractiveTarget(event.target);
    if (!isMiddle && !isLeftBackground) return;
    active = true;
    pointerId = event.pointerId;
    startX = event.clientX;
    startScroll = node.scrollLeft;
    node.dataset.panning = "true";
    try {
      node.setPointerCapture(pointerId);
    } catch {
      // Ignore capture failures for synthetic or detached pointers.
    }
    if (isMiddle) event.preventDefault();
  }

  function onPointerMove(event: PointerEvent): void {
    if (!active || event.pointerId !== pointerId) return;
    node.scrollLeft = startScroll - (event.clientX - startX);
  }

  function stopPan(event: PointerEvent): void {
    if (!active || event.pointerId !== pointerId) return;
    active = false;
    delete node.dataset.panning;
    try {
      if (node.hasPointerCapture(pointerId)) node.releasePointerCapture(pointerId);
    } catch {
      // Ignore release failures when the pointer is already detached.
    }
    pointerId = -1;
  }

  function onWheel(event: WheelEvent): void {
    if (node.scrollWidth <= node.clientWidth + 1) return;
    const absX = Math.abs(event.deltaX);
    const absY = Math.abs(event.deltaY);
    if (absY === 0 || absX > absY) return;
    if (!event.shiftKey && canColumnScrollVertically(event.target, event.deltaY)) return;
    event.preventDefault();
    node.scrollLeft += event.deltaY;
  }

  node.addEventListener("pointerdown", onPointerDown);
  node.addEventListener("pointermove", onPointerMove);
  node.addEventListener("pointerup", stopPan);
  node.addEventListener("pointercancel", stopPan);
  node.addEventListener("wheel", onWheel, { passive: false });

  return {
    destroy() {
      node.removeEventListener("pointerdown", onPointerDown);
      node.removeEventListener("pointermove", onPointerMove);
      node.removeEventListener("pointerup", stopPan);
      node.removeEventListener("pointercancel", stopPan);
      node.removeEventListener("wheel", onWheel);
    },
  };
}

/** Auto-scrolls horizontally when dragging a card close to the left or right viewport edge. */
export function autoScrollBoardOnDrag(container: HTMLElement | null, clientX: number): void {
  if (!container || container.scrollWidth <= container.clientWidth + 1) return;
  const rect = container.getBoundingClientRect();
  const edge = 72;
  const speed = 18;
  if (clientX < rect.left + edge) {
    const ratio = (rect.left + edge - clientX) / edge;
    container.scrollLeft -= Math.ceil(speed * ratio);
  } else if (clientX > rect.right - edge) {
    const ratio = (clientX - (rect.right - edge)) / edge;
    container.scrollLeft += Math.ceil(speed * ratio);
  }
}
