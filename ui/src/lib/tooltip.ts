/** One top-layer tooltip serves explicitly annotated application controls. */
export function tooltipLayer(layer: HTMLElement): { destroy: () => void } {
  let anchor: HTMLElement | null = null;
  let hovered: HTMLElement | null = null;
  let focused: HTMLElement | null = null;
  /** Pressed under a resting pointer: its tooltip would cover the menu it just opened. */
  let pressed: HTMLElement | null = null;
  let opening: ReturnType<typeof setTimeout> | undefined;
  let closing: ReturnType<typeof setTimeout> | undefined;

  function target(node: EventTarget | null): HTMLElement | null {
    return node instanceof Element ? node.closest<HTMLElement>("[data-tooltip]") : null;
  }

  function clearTimers(): void {
    clearTimeout(opening);
    clearTimeout(closing);
    opening = undefined;
    closing = undefined;
  }

  function describe(element: HTMLElement, add: boolean): void {
    const ids = (element.getAttribute("aria-describedby") ?? "").split(" ").filter(Boolean);
    const next = ids.filter((id) => id !== layer.id);
    const text = element.dataset.tooltip ?? "";
    if (
      add &&
      text !== element.getAttribute("aria-label") &&
      text !== element.textContent?.trim()
    ) {
      next.push(layer.id);
    }
    if (next.length) element.setAttribute("aria-describedby", next.join(" "));
    else element.removeAttribute("aria-describedby");
  }

  function hide(): void {
    clearTimers();
    if (anchor) describe(anchor, false);
    anchor = null;
    observer.disconnect();
    resize.disconnect();
    if (layer.matches(":popover-open")) layer.hidePopover();
  }

  function position(): void {
    if (!anchor?.isConnected || !anchor.dataset.tooltip?.trim()) {
      hide();
      return;
    }
    const bounds = anchor.getBoundingClientRect();
    if (!bounds.width || !bounds.height) {
      hide();
      return;
    }
    const width = layer.offsetWidth;
    const height = layer.offsetHeight;
    const gap = 7;
    const inset = 8;
    const below = bounds.bottom + gap;
    const above = bounds.top - gap - height;
    let top = below + height <= window.innerHeight - inset || above < inset ? below : above;
    let left = bounds.left + (bounds.width - width) / 2;
    if (anchor.dataset.tooltipSide === "right") {
      const right = bounds.right + gap;
      const opposite = bounds.left - gap - width;
      if (right + width <= window.innerWidth - inset || opposite >= inset) {
        left = right + width <= window.innerWidth - inset ? right : opposite;
        top = bounds.top + (bounds.height - height) / 2;
      }
    }
    layer.style.left = `${Math.max(inset, Math.min(left, window.innerWidth - width - inset))}px`;
    layer.style.top = `${Math.max(inset, Math.min(top, window.innerHeight - height - inset))}px`;
  }

  const resize = new ResizeObserver(position);
  const observer = new MutationObserver(() => {
    if (!anchor) return;
    layer.textContent = anchor.dataset.tooltip ?? "";
    describe(anchor, true);
    position();
  });

  function show(element: HTMLElement): void {
    hide();
    if (!element.isConnected || !element.dataset.tooltip?.trim()) return;
    // Hover timers can fire after the editor has opened its suggestion list.
    const suggestions = document.querySelector(".lh-slash-menu:not([inert])");
    if (suggestions && !suggestions.contains(element)) return;
    anchor = element;
    layer.textContent = element.dataset.tooltip ?? "";
    // A tooltip opened from a modal must remain inside that dialog's inert boundary.
    (element.closest("dialog[open]") ?? document.body).append(layer);
    layer.showPopover();
    describe(element, true);
    position();
    observer.observe(element, { attributes: true, attributeFilter: ["data-tooltip"] });
    resize.observe(element);
    resize.observe(layer);
  }

  function request(element: HTMLElement | null, delay: number): void {
    clearTimers();
    if (!element?.dataset.tooltip?.trim()) {
      hide();
      return;
    }
    if (anchor === element) return;
    if (anchor) hide();
    // Focus can be restored synchronously while Chromium is opening another popover.
    opening = setTimeout(() => show(element), delay);
  }

  function deferHide(): void {
    clearTimeout(opening);
    clearTimeout(closing);
    closing = setTimeout(() => {
      if (focused) request(focused, 0);
      else if (hovered && hovered !== pressed) request(hovered, 500);
      else hide();
    }, 150);
  }

  function pointerOver(event: PointerEvent): void {
    if (event.pointerType === "touch") return;
    if (event.target instanceof Node && layer.contains(event.target)) {
      clearTimeout(closing);
      return;
    }
    const element = target(event.target);
    if (element === hovered) return;
    hovered = element;
    pressed = null;
    if (element) request(element, 500);
  }

  function pointerOut(event: PointerEvent): void {
    if (event.pointerType === "touch") return;
    const next = event.relatedTarget;
    if (next instanceof Node && (anchor?.contains(next) || layer.contains(next))) return;
    if (target(next) === hovered && hovered) return;
    hovered = null;
    pressed = null;
    deferHide();
  }

  function focusIn(event: FocusEvent): void {
    if (document.documentElement.dataset.focusNavigation === "pointer") return;
    if (!(event.target instanceof Element) || !event.target.matches(":focus-visible")) return;
    focused = target(event.target);
    if (focused) request(focused, 0);
  }

  function focusOut(): void {
    focused = null;
    if (hovered !== anchor) deferHide();
  }

  function keydown(event: KeyboardEvent): void {
    if (event.key !== "Escape" || !anchor) return;
    const ownsFocus =
      event.target instanceof Node &&
      (anchor.contains(event.target) || layer.contains(event.target));
    hide();
    if (ownsFocus) {
      event.preventDefault();
      event.stopPropagation();
    }
  }

  // A stationary pointer can leave a thread tooltip over the editor's new suggestions.
  function input(event: Event): void {
    if (event.target instanceof HTMLElement && event.target.isContentEditable) hide();
  }

  function scroll(event: Event): void {
    if (!(event.target instanceof Node) || !layer.contains(event.target)) hide();
  }

  function pointerDown(event: PointerEvent): void {
    pressed = target(event.target);
    if (!(event.target instanceof Node) || !layer.contains(event.target)) hide();
  }

  document.addEventListener("pointerover", pointerOver);
  document.addEventListener("pointerout", pointerOut);
  document.addEventListener("pointerdown", pointerDown, true);
  document.addEventListener("focusin", focusIn);
  document.addEventListener("focusout", focusOut);
  document.addEventListener("keydown", keydown, true);
  document.addEventListener("input", input, true);
  document.addEventListener("scroll", scroll, true);
  window.addEventListener("resize", hide);
  window.addEventListener("blur", hide);

  return {
    destroy: () => {
      hide();
      document.removeEventListener("pointerover", pointerOver);
      document.removeEventListener("pointerout", pointerOut);
      document.removeEventListener("pointerdown", pointerDown, true);
      document.removeEventListener("focusin", focusIn);
      document.removeEventListener("focusout", focusOut);
      document.removeEventListener("keydown", keydown, true);
      document.removeEventListener("input", input, true);
      document.removeEventListener("scroll", scroll, true);
      window.removeEventListener("resize", hide);
      window.removeEventListener("blur", hide);
    },
  };
}
