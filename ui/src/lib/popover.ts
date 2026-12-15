interface Bounds {
  left: number;
  right?: number;
  top: number;
  bottom: number;
}

/** Place a menu in the visible viewport, choosing the side with enough room. */
export function popoverPlacement(
  anchor: Bounds,
  viewport: { left: number; top: number; width: number; height: number },
  width: number,
  height: number,
  preferred: "above" | "below" = "above",
  align: "start" | "end" = "start",
): { left: number; top: number; width: number; maxHeight: number } {
  const margin = 8;
  const leftEdge = viewport.left + margin;
  const topEdge = viewport.top + margin;
  const rightEdge = viewport.left + viewport.width - margin;
  const bottomEdge = viewport.top + viewport.height - margin;
  const above = Math.max(0, anchor.top - topEdge - margin);
  const below = Math.max(0, bottomEdge - anchor.bottom - margin);
  const opensAbove =
    preferred === "above"
      ? above >= height || above >= below
      : !(below >= height || below >= above);
  const maxHeight = Math.min(
    height,
    opensAbove ? above : below,
    Math.max(0, viewport.height - margin * 2),
  );
  const menuWidth = Math.min(width, Math.max(0, rightEdge - leftEdge));
  const start =
    align === "end" && anchor.right !== undefined ? anchor.right - menuWidth : anchor.left;
  return {
    width: menuWidth,
    maxHeight,
    left: Math.max(leftEdge, Math.min(start, rightEdge - menuWidth)),
    top: Math.max(
      topEdge,
      Math.min(
        opensAbove ? anchor.top - margin - maxHeight : anchor.bottom + margin,
        bottomEdge - maxHeight,
      ),
    ),
  };
}

export function visibleViewport() {
  const visible = window.visualViewport;
  return {
    left: visible?.offsetLeft ?? 0,
    top: visible?.offsetTop ?? 0,
    width: visible?.width ?? window.innerWidth,
    height: visible?.height ?? window.innerHeight,
  };
}

/** Measure a native popover only once it is open; localized rows can wrap. */
export function placeOpenMenu(
  menu: HTMLElement,
  anchor: Bounds,
  align: "start" | "end" = "start",
): void {
  if (!menu.matches(":popover-open")) return;
  const viewport = visibleViewport();
  const available = Math.max(0, viewport.width - 16);
  menu.style.maxHeight = "";
  menu.style.minWidth = "";
  menu.style.maxWidth = `${available}px`;
  if (menu.offsetWidth > available) menu.style.minWidth = "0";
  const placement = popoverPlacement(
    anchor,
    viewport,
    menu.offsetWidth,
    menu.offsetHeight,
    "below",
    align,
  );
  menu.style.left = `${placement.left}px`;
  menu.style.top = `${placement.top}px`;
  menu.style.maxHeight = `${placement.maxHeight}px`;
  menu.style.setProperty("--overlay-offset", placement.top < anchor.top ? "0 4px" : "0 -4px");
}
