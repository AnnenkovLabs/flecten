<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import { overlayPresence } from "../lib/overlay-presence";
  import { popoverPlacement, visibleViewport } from "../lib/popover";

  interface Props {
    anchor: HTMLElement | null;
    /** Pointer context menus open at the click; the anchor still owns focus and visibility. */
    point?: { x: number; y: number } | undefined;
    label: string;
    id?: string;
    role?: "dialog" | "menu";
    menuOpener?: HTMLElement | null | undefined;
    menuFocus?: "first" | "last";
    align?: "start" | "end";
    width?: number;
    maxHeight?: number;
    preferred?: "above" | "below";
    class?: string;
    onClose: () => void;
    onkeydown?: (event: KeyboardEvent) => void;
    children: Snippet;
  }

  let {
    anchor, point, label, id, role = "dialog", align = "start",
    menuOpener, menuFocus = "first",
    width = 304, maxHeight = 328, preferred = "above",
    class: className = "", onClose, onkeydown, children,
  }: Props = $props();
  let menu: HTMLDivElement;

  function enabledItems(): HTMLButtonElement[] {
    return [...menu.querySelectorAll<HTMLButtonElement>('[role^="menuitem"]:enabled')];
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (onkeydown) return onkeydown(event);
    if (role !== "menu" || event.isComposing) return;
    if (event.key === "Escape" || event.key === "Tab") {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
      }
      // beforetoggle may synchronously unmount the trigger reference.
      const target = menuOpener?.isConnected ? menuOpener : anchor;
      menu.hidePopover();
      target?.focus({ preventScroll: true });
      return;
    }
    const items = enabledItems();
    const index = items.findIndex((item) => item === document.activeElement);
    let next: HTMLButtonElement | undefined;
    if (event.key === "Home") next = items[0];
    else if (event.key === "End") next = items.at(-1);
    else if (event.key === "ArrowDown") next = items[index + 1] ?? items[0];
    else if (event.key === "ArrowUp") next = items[index - 1] ?? items.at(-1);
    else return;
    event.preventDefault();
    next?.focus();
  }

  onMount(() => {
    function position(): void {
      if (!anchor?.isConnected || !menu?.matches(":popover-open") || menu.inert) return;
      const viewport = visibleViewport();
      const bounds = anchor.getBoundingClientRect();
      if (!bounds.width || !bounds.height) return;
      const trigger = point
        ? { left: point.x, right: point.x, top: point.y, bottom: point.y }
        : bounds;
      const placement = popoverPlacement(trigger, viewport, width, maxHeight, preferred, align);
      const above = placement.top < trigger.top;
      menu.dataset.side = above ? "above" : "below";
      menu.style.setProperty("--overlay-offset", above ? "0 4px" : "0 -4px");
      menu.style.width = `${placement.width}px`;
      menu.style.maxHeight = `${placement.maxHeight}px`;
      menu.style.left = `${placement.left}px`;
      // Short menus sit against their trigger instead of reserving their maximum height.
      const height = menu.offsetHeight;
      const top = above
        ? placement.top + placement.maxHeight - height
        : placement.top;
      menu.style.top = `${Math.max(viewport.top + 8,
        Math.min(top, viewport.top + viewport.height - 8 - height))}px`;
    }
    function onOpen(): void {
      if (!menu?.matches(":popover-open") || menu.inert) return;
      position();
      if (role === "menu" && !onkeydown) enabledItems().at(menuFocus === "last" ? -1 : 0)?.focus();
    }
    function onToggle(event: ToggleEvent): void {
      if (event.newState === "open") queueMicrotask(onOpen);
    }
    function onWindowPointerDown(event: PointerEvent): void {
      if (!(anchor instanceof HTMLButtonElement)) return;
      if (!(event.target instanceof Node) || !anchor.contains(event.target)) return;
      if (!menu.matches(":popover-open")) return;
      const target = anchor;
      const suppressClick = (clickEvent: MouseEvent): void => {
        clickEvent.preventDefault();
        clickEvent.stopPropagation();
        clickEvent.stopImmediatePropagation();
      };
      target.addEventListener("click", suppressClick, { capture: true, once: true });
      const cleanup = (): void => {
        window.removeEventListener("pointerup", cleanup, true);
        window.removeEventListener("pointercancel", cleanup, true);
        setTimeout(() => target.removeEventListener("click", suppressClick, true), 0);
      };
      window.addEventListener("pointerup", cleanup, { capture: true, once: true });
      window.addEventListener("pointercancel", cleanup, { capture: true, once: true });
      event.preventDefault();
      event.stopPropagation();
      menu.hidePopover();
      target.focus({ preventScroll: true });
    }
    menu.addEventListener("beforetoggle", onToggle);
    window.addEventListener("pointerdown", onWindowPointerDown, true);
    if (!menu.matches(":popover-open")) menu.showPopover();
    else queueMicrotask(onOpen);
    position();
    const observer = new ResizeObserver(position);
    observer.observe(menu);
    let seenAnchor = false;
    const visibility = new IntersectionObserver((entries) => {
      for (const entry of entries) {
        if (entry.isIntersecting) seenAnchor = true;
        else if (seenAnchor && menu?.matches(":popover-open")) menu.hidePopover();
      }
    });
    if (anchor) {
      observer.observe(anchor);
      visibility.observe(anchor);
    }
    window.addEventListener("resize", position);
    window.addEventListener("scroll", position, true);
    window.visualViewport?.addEventListener("resize", position);
    window.visualViewport?.addEventListener("scroll", position);
    return () => {
      observer.disconnect();
      visibility.disconnect();
      menu.removeEventListener("beforetoggle", onToggle);
      window.removeEventListener("pointerdown", onWindowPointerDown, true);
      window.removeEventListener("resize", position);
      window.removeEventListener("scroll", position, true);
      window.visualViewport?.removeEventListener("resize", position);
      window.visualViewport?.removeEventListener("scroll", position);
    };
  });

</script>

<div
  bind:this={menu}
  class="floating-menu {className}"
  popover="auto"
  transition:overlayPresence|global
  {role}
  {id}
  aria-label={label}
  tabindex="-1"
  onkeydown={handleKeydown}
  onbeforetoggle={(event) => { if (event.newState === "closed" && event.currentTarget.isConnected && !event.currentTarget.inert) onClose(); }}
>
  {@render children()}
</div>

<style>
  .floating-menu {
    -webkit-app-region: no-drag;
    app-region: no-drag;
    position: fixed;
    inset: auto;
    margin: 0;
    padding: 0;
    overflow: hidden;
    border: 1px solid var(--line-strong);
    border-radius: calc(10px * var(--round));
    background: var(--surface);
    color: var(--text);
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35), inset 0 1px 0 rgba(240, 239, 237, 0.06);
  }

  .floating-menu[role="menu"] {
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  .floating-menu:popover-open {
    display: flex;
    flex-direction: column;
  }
</style>
