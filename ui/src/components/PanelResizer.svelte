<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import { clampPanelWidth, PANEL_MIN_WIDTH, PANEL_WIDTH_KEY, panelMaxWidth } from "../lib/panel-width";
  import { readPreference } from "../lib/preference-storage";

  interface Props {
    /** The panel; its parent is the grid that holds it beside the conversation. */
    panel: HTMLElement | null;
    hidden: boolean;
    focusable: boolean;
    dragging: boolean;
  }

  let { panel, hidden, focusable, dragging = $bindable() }: Props = $props();

  /** The width asked for; what is painted is this clamped to the room there is. */
  let wanted: number | null = null;
  let room = $state(0);
  let current = $state(0);
  let drag: { startX: number; startWidth: number } | null = null;

  function paint(): void {
    if (wanted === null || !room) return;
    panel?.parentElement?.style.setProperty("--panel-w", `${clampPanelWidth(wanted, room)}px`);
  }

  function resize(value: number): void {
    wanted = clampPanelWidth(value, room);
    paint();
  }

  function persist(): void {
    try {
      if (wanted !== null) localStorage.setItem(PANEL_WIDTH_KEY, String(wanted));
    } catch {
      // Storage can be unavailable in private windows; resizing still works.
    }
  }

  function reset(): void {
    wanted = null;
    panel?.parentElement?.style.removeProperty("--panel-w");
    try {
      localStorage.removeItem(PANEL_WIDTH_KEY);
    } catch {
      // As above.
    }
  }

  const measured = (): number => Math.round(panel?.getBoundingClientRect().width ?? current);

  function onPointerMove(event: PointerEvent): void {
    if (drag) resize(drag.startWidth + drag.startX - event.clientX);
  }

  function stopDrag(): void {
    window.removeEventListener("pointermove", onPointerMove);
    window.removeEventListener("pointerup", stopDrag);
    window.removeEventListener("pointercancel", stopDrag);
    if (!drag) return;
    drag = null;
    dragging = false;
    persist();
  }

  function onPointerDown(event: PointerEvent): void {
    if (event.button !== 0 || hidden) return;
    event.preventDefault();
    drag = { startX: event.clientX, startWidth: measured() };
    dragging = true;
    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", stopDrag);
    window.addEventListener("pointercancel", stopDrag);
  }

  function onKeydown(event: KeyboardEvent): void {
    const step = event.shiftKey ? 64 : 16;
    let next: number;
    if (event.key === "ArrowLeft") next = measured() + step;
    else if (event.key === "ArrowRight") next = measured() - step;
    else if (event.key === "Home") next = PANEL_MIN_WIDTH;
    else if (event.key === "End") next = panelMaxWidth(room);
    else return;
    event.preventDefault();
    resize(next);
    persist();
  }

  onMount(() => {
    const stored = Number(readPreference(PANEL_WIDTH_KEY, "liquid.inspector-width") ?? Number.NaN);
    if (Number.isFinite(stored)) wanted = stored;
  });

  $effect(() => {
    const node = panel;
    const parent = node?.parentElement;
    if (!node || !parent) return;
    const observer = new ResizeObserver(() => {
      // A hidden workspace measures nothing and must not shrink the panel.
      if (!parent.clientWidth) return;
      room = parent.clientWidth;
      current = node.clientWidth;
      paint();
    });
    observer.observe(parent);
    observer.observe(node);
    return () => observer.disconnect();
  });

  onDestroy(stopDrag);
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  {hidden}
  class="resizer"
  class:is-active={dragging}
  role="separator"
  aria-orientation="vertical"
  aria-label={t("Panel width")}
  aria-valuemin={PANEL_MIN_WIDTH}
  aria-valuemax={panelMaxWidth(room)}
  aria-valuenow={current}
  aria-valuetext={t("{0} pixels", [current])}
  tabindex={focusable ? 0 : -1}
  data-tooltip={t("Drag to resize. Double-click to reset.")}
  onpointerdown={onPointerDown}
  onkeydown={onKeydown}
  ondblclick={reset}
></div>

<style>
  .resizer {
    position: absolute;
    inset-block: 0;
    left: 0;
    z-index: 6;
    width: 10px;
    cursor: col-resize;
    touch-action: none;
    outline: none;
  }

  .resizer::after {
    content: "";
    position: absolute;
    inset-block: 0;
    left: 0;
    width: 2px;
    background: transparent;
    transition: background 180ms var(--ease);
  }

  .resizer:hover::after,
  .resizer:focus-visible::after,
  .resizer.is-active::after {
    background: var(--primary);
  }

  .resizer:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 2px;
  }
</style>
