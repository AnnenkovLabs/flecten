<script lang="ts">
  import { t } from "../../../lib/i18n.svelte";
  import { modLabel } from "../../../lib/platform";
  import { clock } from "../../../lib/themes/flexure/motion";
  import { saveFlexure } from "../../../lib/themes/flexure/preferences";
  import { SIDEBAR_WIDTH, type StringEdge } from "../../../lib/themes/flexure/string";

  let { string, width, collapsed, nameAt, onToggle, onResize }: {
    string: StringEdge;
    /** Width of the open sidebar. */
    width: number;
    collapsed: boolean;
    /** The chat whose place on the string is at this height. */
    nameAt: (y: number) => string | undefined;
    onToggle: () => void;
    onResize: (width: number) => void;
  } = $props();

  /** Narrower than this the sidebar folds away. */
  const FOLD_AT = 170;
  let drag: { x: number; width: number; moved: boolean } | null = null;
  let hint = $state<{ y: number; text: string } | null>(null);

  $effect(() => {
    string.width.to = collapsed ? SIDEBAR_WIDTH.shut : width;
    if (!collapsed) hint = null;
    clock.wake();
  });

  function down(event: PointerEvent & { currentTarget: HTMLElement }): void {
    if (event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    drag = { x: event.clientX, width: string.width.to, moved: false };
  }

  function move(event: PointerEvent): void {
    string.pull.y = event.clientY;
    if (!drag) {
      const text = collapsed ? nameAt(event.clientY) : undefined;
      hint = text ? { y: event.clientY, text } : null;
      return;
    }
    const by = event.clientX - drag.x;
    if (Math.abs(by) > 4) drag.moved = true;
    if (!drag.moved) return;
    string.pull.a.to = Math.max(-34, Math.min(34, by * 0.4));
    const next = drag.width + by;
    if (next < FOLD_AT !== collapsed) onToggle();
    if (next >= FOLD_AT) onResize(Math.max(SIDEBAR_WIDTH.min, Math.min(SIDEBAR_WIDTH.max, next)));
    clock.wake();
  }

  function release(): void {
    if (drag?.moved) saveFlexure({ width });
    else if (drag) onToggle();
    drop();
  }

  function drop(): void {
    drag = null;
    string.pull.a.to = 0;
    clock.wake();
  }

  function pluck(event: PointerEvent): void {
    if (drag) return;
    string.pull.y = event.clientY;
    string.pull.a.d = 130;
    clock.wake();
  }

  function key(event: KeyboardEvent): void {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      onToggle();
      return;
    }
    const by = event.key === "ArrowLeft" ? -16 : event.key === "ArrowRight" ? 16 : 0;
    if (!by || collapsed) return;
    event.preventDefault();
    const next = Math.max(SIDEBAR_WIDTH.min, Math.min(SIDEBAR_WIDTH.max, width + by));
    onResize(next);
    saveFlexure({ width: next });
  }

  const label = $derived(collapsed ? t("Show projects panel") : t("Collapse projects panel"));
</script>

<canvas class="string" aria-hidden="true" {@attach string.canvas}></canvas>
<!-- A separator that can be focused and moved is a window splitter. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  class="handle"
  role="separator"
  tabindex="0"
  aria-orientation="vertical"
  aria-label={label}
  aria-valuemin={SIDEBAR_WIDTH.shut}
  aria-valuemax={SIDEBAR_WIDTH.max}
  aria-valuenow={Math.round(collapsed ? SIDEBAR_WIDTH.shut : width)}
  data-tooltip={collapsed ? undefined : `${label} (${modLabel}+B)`}
  onpointerdown={down}
  onpointermove={move}
  onpointerup={release}
  onpointercancel={drop}
  onpointerenter={pluck}
  onpointerleave={() => (hint = null)}
  onkeydown={key}
></div>
{#if hint}<span class="hint" style:top={`${hint.y}px`} aria-hidden="true">{hint.text}</span>{/if}

<style>
  .string {
    position: absolute;
    top: 0;
    left: 0;
    color: var(--sidebar);
    pointer-events: none;
  }

  .handle {
    position: absolute;
    z-index: 4;
    top: 0;
    bottom: 0;
    left: calc(var(--string-w) - 6px);
    width: 14px;
    cursor: col-resize;
    touch-action: none;
    -webkit-app-region: no-drag;
  }

  .handle:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: -5px;
  }

  .hint {
    position: absolute;
    z-index: 5;
    left: 28px;
    max-width: 320px;
    padding: 5px 10px;
    overflow: hidden;
    translate: 0 -50%;
    border-radius: var(--r1);
    background: var(--raised);
    box-shadow: var(--rim), var(--cast1);
    color: var(--text);
    font-size: 12.5px;
    text-overflow: ellipsis;
    white-space: nowrap;
    pointer-events: none;
  }
</style>
