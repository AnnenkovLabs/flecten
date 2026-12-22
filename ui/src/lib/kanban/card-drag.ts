import { autoScrollBoardOnDrag } from "./board-pan";
import {
  type CardDropTarget,
  type CardPhysicsState,
  cardPhysicsStyle,
  clamp,
  createCardPhysics,
  type DropSlotCard,
  resolveDropSlot,
  stepCardPhysics,
} from "./card-physics";

const NO_DRAG_SELECTOR =
  ".kb-icon-btn, .kb-chat-pill, input, textarea, select, a, [contenteditable='true']";
const DRAG_THRESHOLD_PX = 5;
const COLUMN_GAP_SNAP_PX = 20;
const VERTICAL_SCROLL_EDGE_PX = 56;
const VERTICAL_SCROLL_SPEED = 14;

export interface CardDragStart {
  cardId: string;
  width: number;
  style: string;
}

export interface CardDragEnd {
  cardId: string;
  target: CardDropTarget | null;
  physics: CardPhysicsState;
  cancelled: boolean;
}

export interface KanbanCardDragOptions {
  getScrollContainer: () => HTMLElement | null;
  onStart: (session: CardDragStart) => void;
  onStyleChange: (style: string) => void;
  onTargetChange: (target: CardDropTarget | null) => void;
  onEnd: (result: CardDragEnd) => void;
}

interface PendingDrag {
  cardId: string;
  pointerId: number;
  startX: number;
  startY: number;
  lastX: number;
  lastY: number;
  rect: DOMRect;
  active: boolean;
  captured: boolean;
  reducedMotion: boolean;
  physics: CardPhysicsState | null;
  lastFrameAt: number;
  rafId: number;
  lastTarget: CardDropTarget | null;
}

function prefersReducedMotion(): boolean {
  return (
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

function sameDropTarget(a: CardDropTarget | null, b: CardDropTarget | null): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  return a.columnId === b.columnId && a.beforeCardId === b.beforeCardId;
}

function findColumnElement(
  root: HTMLElement,
  clientX: number,
  clientY: number,
): HTMLElement | null {
  const hit = document.elementFromPoint(clientX, clientY);
  if (!(hit instanceof Element)) return null;
  const direct = hit.closest<HTMLElement>("[data-col-id]");
  if (direct && root.contains(direct)) return direct;
  if (!hit.closest(".kb-board-scroll")) return null;

  let closest: HTMLElement | null = null;
  let bestDist = COLUMN_GAP_SNAP_PX;
  for (const col of root.querySelectorAll<HTMLElement>("[data-col-id]")) {
    const rect = col.getBoundingClientRect();
    if (clientY < rect.top - 12 || clientY > rect.bottom + 12) continue;
    const dist = Math.max(0, rect.left - clientX, clientX - rect.right);
    if (dist <= bestDist) {
      bestDist = dist;
      closest = col;
    }
  }
  return closest;
}

function detectDropTarget(
  root: HTMLElement,
  clientX: number,
  clientY: number,
  draggedCardId: string,
): CardDropTarget | null {
  const colEl = findColumnElement(root, clientX, clientY);
  const columnId = colEl?.dataset.colId;
  if (!colEl || !columnId) return null;
  const listEl = colEl.querySelector<HTMLElement>(".kb-col-list");
  if (!listEl) return { columnId };

  const slots: DropSlotCard[] = [];
  for (const cardEl of listEl.querySelectorAll<HTMLElement>("[data-card-id]")) {
    const id = cardEl.dataset.cardId;
    if (!id) continue;
    const rect = cardEl.getBoundingClientRect();
    slots.push({ id, midY: rect.top + rect.height * 0.5 });
  }
  return resolveDropSlot(columnId, slots, clientY, draggedCardId);
}

function autoScrollColumnOnDrag(root: HTMLElement, clientX: number, clientY: number): void {
  const colEl = findColumnElement(root, clientX, clientY);
  const listEl = colEl?.querySelector<HTMLElement>(".kb-col-list");
  if (!listEl || listEl.scrollHeight <= listEl.clientHeight + 1) return;
  const rect = listEl.getBoundingClientRect();
  if (clientY < rect.top + VERTICAL_SCROLL_EDGE_PX) {
    const ratio = (rect.top + VERTICAL_SCROLL_EDGE_PX - clientY) / VERTICAL_SCROLL_EDGE_PX;
    listEl.scrollTop -= Math.ceil(VERTICAL_SCROLL_SPEED * clamp(ratio, 0, 1));
  } else if (clientY > rect.bottom - VERTICAL_SCROLL_EDGE_PX) {
    const ratio = (clientY - (rect.bottom - VERTICAL_SCROLL_EDGE_PX)) / VERTICAL_SCROLL_EDGE_PX;
    listEl.scrollTop += Math.ceil(VERTICAL_SCROLL_SPEED * clamp(ratio, 0, 1));
  }
}

function suppressNextClick(): void {
  const blockClick = (event: MouseEvent): void => {
    // Only suppress the pointer-generated click, not keyboard or assistive activation.
    if (event.detail === 0) return;
    event.preventDefault();
    event.stopPropagation();
  };
  window.addEventListener("click", blockClick, { capture: true, once: true });
  window.setTimeout(() => {
    window.removeEventListener("click", blockClick, { capture: true });
  }, 80);
}

/**
 * Svelte action turning Kanban cards into physical, pointer-driven draggable tiles
 * with pinch-pivot pendulum inertia, dynamic elevation, and edge auto-scroll.
 */
export function kanbanCardDrag(
  node: HTMLElement,
  initialOptions: KanbanCardDragOptions,
): { update: (next: KanbanCardDragOptions) => void; destroy: () => void } {
  let options = initialOptions;
  let pending: PendingDrag | null = null;

  function stopTracking(): void {
    if (pending) {
      if (pending.rafId) cancelAnimationFrame(pending.rafId);
      if (pending.captured) {
        try {
          if (node.hasPointerCapture(pending.pointerId)) {
            node.releasePointerCapture(pending.pointerId);
          }
        } catch {
          // Ignore release failures when the pointer is already detached.
        }
      }
    }
    pending = null;
    document.body.classList.remove("kb-is-dragging");
    window.removeEventListener("pointermove", onPointerMove);
    window.removeEventListener("pointerup", onPointerUp);
    window.removeEventListener("pointercancel", onPointerCancel);
    window.removeEventListener("keydown", onKeyDown, true);
    window.removeEventListener("blur", onWindowBlur);
  }

  function tickFrame(now: number): void {
    if (!pending?.active || !pending.physics) return;
    const dt = pending.lastFrameAt > 0 ? (now - pending.lastFrameAt) / 1000 : 1 / 60;
    pending.lastFrameAt = now;

    autoScrollBoardOnDrag(options.getScrollContainer(), pending.lastX);
    autoScrollColumnOnDrag(node, pending.lastX, pending.lastY);

    pending.physics = stepCardPhysics(
      pending.physics,
      { x: pending.lastX, y: pending.lastY },
      dt,
      pending.reducedMotion,
    );
    options.onStyleChange(cardPhysicsStyle(pending.physics));

    const nextTarget = detectDropTarget(node, pending.lastX, pending.lastY, pending.cardId);
    if (!sameDropTarget(pending.lastTarget, nextTarget)) {
      pending.lastTarget = nextTarget;
      options.onTargetChange(nextTarget);
    }

    pending.rafId = requestAnimationFrame(tickFrame);
  }

  function activateDrag(event: PointerEvent): void {
    if (!pending) return;
    pending.active = true;
    pending.reducedMotion = prefersReducedMotion();
    try {
      node.setPointerCapture(pending.pointerId);
      pending.captured = true;
    } catch {
      pending.captured = false;
    }
    const initial = createCardPhysics(
      pending.rect,
      { x: pending.startX, y: pending.startY },
      pending.reducedMotion,
    );
    pending.physics = stepCardPhysics(
      initial,
      { x: event.clientX, y: event.clientY },
      1 / 60,
      pending.reducedMotion,
    );
    pending.lastFrameAt = performance.now();
    document.body.classList.add("kb-is-dragging");
    options.onStart({
      cardId: pending.cardId,
      width: pending.rect.width,
      style: cardPhysicsStyle(pending.physics),
    });
    const target = detectDropTarget(node, event.clientX, event.clientY, pending.cardId);
    pending.lastTarget = target;
    options.onTargetChange(target);
    pending.rafId = requestAnimationFrame(tickFrame);
  }

  function onPointerDown(event: PointerEvent): void {
    if (window.innerWidth < 720) return;
    if (event.button !== 0 || pending) return;
    if (!(event.target instanceof Element)) return;
    if (event.target.closest(NO_DRAG_SELECTOR)) return;
    const cardEl = event.target.closest<HTMLElement>("[data-card-id]");
    const cardId = cardEl?.dataset.cardId;
    if (!cardEl || !cardId) return;

    pending = {
      cardId,
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      lastX: event.clientX,
      lastY: event.clientY,
      rect: cardEl.getBoundingClientRect(),
      active: false,
      captured: false,
      reducedMotion: false,
      physics: null,
      lastFrameAt: 0,
      rafId: 0,
      lastTarget: null,
    };

    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", onPointerUp);
    window.addEventListener("pointercancel", onPointerCancel);
    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("blur", onWindowBlur);
  }

  function onPointerMove(event: PointerEvent): void {
    if (!pending || event.pointerId !== pending.pointerId) return;
    pending.lastX = event.clientX;
    pending.lastY = event.clientY;
    if (!pending.active) {
      const dist = Math.hypot(event.clientX - pending.startX, event.clientY - pending.startY);
      if (dist < DRAG_THRESHOLD_PX) return;
      activateDrag(event);
    }
    event.preventDefault();
  }

  function finish(cancelled: boolean): void {
    if (!pending) return;
    const { active, cardId, lastTarget, physics } = pending;
    stopTracking();
    if (!active || !physics) return;
    if (!cancelled) suppressNextClick();
    options.onEnd({
      cardId,
      target: cancelled ? null : lastTarget,
      physics,
      cancelled,
    });
  }

  function onPointerUp(event: PointerEvent): void {
    if (!pending || event.pointerId !== pending.pointerId) return;
    finish(false);
  }

  function onPointerCancel(event: PointerEvent): void {
    if (!pending || event.pointerId !== pending.pointerId) return;
    finish(true);
  }

  function onKeyDown(event: KeyboardEvent): void {
    if (event.key !== "Escape" || !pending) return;
    if (pending.active) {
      event.preventDefault();
      event.stopPropagation();
    }
    finish(true);
  }

  function onWindowBlur(): void {
    finish(true);
  }

  node.addEventListener("pointerdown", onPointerDown);

  return {
    update(next: KanbanCardDragOptions) {
      options = next;
    },
    destroy() {
      node.removeEventListener("pointerdown", onPointerDown);
      stopTracking();
    },
  };
}

/** Smoothly settles a dropped Kanban card from its airborne drag pose into its final slot. */
export function animateCardLanding(
  container: HTMLElement | null,
  cardId: string,
  finalPhysics: CardPhysicsState,
): void {
  if (!container || prefersReducedMotion()) return;
  let landed: HTMLElement | null = null;
  for (const el of container.querySelectorAll<HTMLElement>("[data-card-id]")) {
    if (el.dataset.cardId === cardId) {
      landed = el;
      break;
    }
  }
  if (!landed || typeof landed.animate !== "function") return;
  const dest = landed.getBoundingClientRect();
  const dx = clamp(finalPhysics.x - dest.left, -600, 600);
  const dy = clamp(finalPhysics.y - dest.top, -600, 600);
  const rebound = clamp(-finalPhysics.angle * 0.14, -2.2, 2.2);
  const origin = `${finalPhysics.pivotX.toFixed(1)}px ${finalPhysics.pivotY.toFixed(1)}px`;
  const startTransform = [
    `translate3d(${dx.toFixed(1)}px, ${dy.toFixed(1)}px, 0)`,
    `rotate(${finalPhysics.angle.toFixed(2)}deg)`,
    `scale(${finalPhysics.scale.toFixed(4)})`,
  ].join(" ");

  landed.animate(
    [
      {
        transformOrigin: origin,
        transform: startTransform,
        boxShadow: "0 20px 36px rgba(0, 0, 0, 0.45), inset 0 1px 0 rgba(255, 255, 255, 0.16)",
      },
      {
        transformOrigin: origin,
        transform: `translate3d(0, 1.5px, 0) rotate(${rebound.toFixed(2)}deg) scale(0.992)`,
        offset: 0.72,
      },
      {
        transformOrigin: origin,
        transform: "translate3d(0, 0, 0) rotate(0deg) scale(1)",
      },
    ],
    {
      duration: 270,
      easing: "cubic-bezier(0.22, 1, 0.36, 1)",
    },
  );
}
