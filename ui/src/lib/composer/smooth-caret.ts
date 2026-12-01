import type { Editor } from "@tiptap/core";
import { prefersReducedMotion } from "../motion";

export interface CaretRect {
  left: number;
  top: number;
  bottom: number;
}

export interface CaretBox {
  left: number;
  top: number;
  bottom: number;
}

export interface CaretGeometry {
  x: number;
  y: number;
  height: number;
  visible: boolean;
}

const TYPING_HOLD_MS = 420;
const MOVE_HOLD_MS = 220;
const MIN_CARET_HEIGHT = 15;

export function snapDevicePx(value: number, dpr = 1): number {
  const safeDpr = Number.isFinite(dpr) && dpr > 0 ? Math.min(4, dpr) : 1;
  return Math.round(value * safeDpr) / safeDpr;
}

export function computeCaretGeometry(
  coords: CaretRect,
  hostRect: CaretBox,
  editorRect: CaretBox,
  fallbackHeight: number,
  dpr = 1,
): CaretGeometry {
  const rawHeight = coords.bottom - coords.top;
  const height = Math.max(
    MIN_CARET_HEIGHT,
    snapDevicePx(rawHeight >= 8 ? rawHeight : fallbackHeight, dpr),
  );
  const top = coords.top;
  const bottom = top + height;
  const visible = bottom > editorRect.top + 1 && top < editorRect.bottom - 1;
  return {
    x: snapDevicePx(coords.left - hostRect.left, dpr),
    y: snapDevicePx(top - hostRect.top, dpr),
    height,
    visible,
  };
}

interface SmoothCaretOptions {
  host: HTMLElement;
  caret: HTMLElement;
  editor: () => Editor | null;
  isSuspended?: () => boolean;
}

export class SmoothCaretController {
  #raf = 0;
  #snapRaf = 0;
  #blinkTimer: ReturnType<typeof setTimeout> | null = null;
  #resizeObserver: ResizeObserver | null = null;
  #editorDom: HTMLElement | null = null;
  #composing = false;
  #pendingTyping = false;
  #pendingSnap = false;
  #visible = false;
  #lastX = Number.NaN;
  #lastY = Number.NaN;
  #lastH = Number.NaN;

  constructor(private readonly options: SmoothCaretOptions) {}

  attach(editorDom: HTMLElement): void {
    this.detachListeners();
    this.#editorDom = editorDom;
    editorDom.addEventListener("scroll", this.#onScroll, { passive: true });
    editorDom.addEventListener("compositionstart", this.#onCompositionStart);
    editorDom.addEventListener("compositionend", this.#onCompositionEnd);
    if (typeof ResizeObserver === "function") {
      this.#resizeObserver = new ResizeObserver(() => this.queue({ snap: true }));
      this.#resizeObserver.observe(this.options.host);
      this.#resizeObserver.observe(editorDom);
    }
    this.queue({ snap: true });
  }

  queue(opts: { typing?: boolean; snap?: boolean } = {}): void {
    this.#pendingTyping ||= Boolean(opts.typing);
    this.#pendingSnap ||= Boolean(opts.snap);
    if (this.#raf) return;
    this.#raf = requestAnimationFrame(() => {
      this.#raf = 0;
      const typing = this.#pendingTyping;
      const snap = this.#pendingSnap;
      this.#pendingTyping = false;
      this.#pendingSnap = false;
      this.sync(typing, snap);
    });
  }

  hide(): void {
    const { caret } = this.options;
    if (this.#blinkTimer) {
      clearTimeout(this.#blinkTimer);
      this.#blinkTimer = null;
    }
    this.#visible = false;
    caret.removeAttribute("data-visible");
    caret.removeAttribute("data-typing");
    this.#editorDom?.removeAttribute("data-smooth-caret");
  }

  sync(isTyping = false, snap = false): void {
    const editor = this.options.editor();
    const editorDom = editor?.view.dom ?? this.#editorDom;
    if (
      !editor ||
      !editorDom ||
      prefersReducedMotion() ||
      this.#composing ||
      this.options.isSuspended?.() ||
      !editor.isFocused ||
      !editor.state.selection.empty
    ) {
      this.hide();
      return;
    }

    let coords: CaretRect;
    try {
      coords = editor.view.coordsAtPos(editor.state.selection.from);
    } catch {
      this.hide();
      return;
    }

    const hostRect = this.options.host.getBoundingClientRect();
    const editorRect = editorDom.getBoundingClientRect();
    const computed = getComputedStyle(editorDom);
    const fontSize = parseFloat(computed.fontSize) || 16;
    const lineHeight = parseFloat(computed.lineHeight) || fontSize * 1.45;
    const dpr = typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1;
    const geom = computeCaretGeometry(coords, hostRect, editorRect, lineHeight, dpr);

    if (!geom.visible) {
      this.hide();
      return;
    }

    const { caret } = this.options;
    const moved = geom.x !== this.#lastX || geom.y !== this.#lastY;
    const resized = geom.height !== this.#lastH;
    const shouldSnap = snap || !this.#visible;
    const transform = `translate3d(${geom.x}px, ${geom.y}px, 0)`;

    if (shouldSnap) {
      if (this.#snapRaf) cancelAnimationFrame(this.#snapRaf);
      caret.style.transition = "none";
      caret.style.transform = transform;
      caret.style.height = `${geom.height}px`;
      this.#snapRaf = requestAnimationFrame(() => {
        this.#snapRaf = 0;
        if (caret.isConnected) caret.style.transition = "";
      });
    } else {
      if (moved) caret.style.transform = transform;
      if (resized) caret.style.height = `${geom.height}px`;
    }

    this.#lastX = geom.x;
    this.#lastY = geom.y;
    this.#lastH = geom.height;
    this.#visible = true;

    caret.setAttribute("data-visible", "1");
    editorDom.setAttribute("data-smooth-caret", "1");

    const holdMs = isTyping ? TYPING_HOLD_MS : moved ? MOVE_HOLD_MS : 0;
    if (holdMs > 0) {
      caret.setAttribute("data-typing", "1");
      if (this.#blinkTimer) clearTimeout(this.#blinkTimer);
      this.#blinkTimer = setTimeout(() => {
        this.#blinkTimer = null;
        if (caret.isConnected) caret.removeAttribute("data-typing");
      }, holdMs);
    }
  }

  destroy(): void {
    if (this.#raf) {
      cancelAnimationFrame(this.#raf);
      this.#raf = 0;
    }
    if (this.#snapRaf) {
      cancelAnimationFrame(this.#snapRaf);
      this.#snapRaf = 0;
    }
    this.hide();
    this.detachListeners();
  }

  private detachListeners(): void {
    if (this.#editorDom) {
      this.#editorDom.removeEventListener("scroll", this.#onScroll);
      this.#editorDom.removeEventListener("compositionstart", this.#onCompositionStart);
      this.#editorDom.removeEventListener("compositionend", this.#onCompositionEnd);
      this.#editorDom.removeAttribute("data-smooth-caret");
      this.#editorDom = null;
    }
    this.#resizeObserver?.disconnect();
    this.#resizeObserver = null;
  }

  readonly #onScroll = (): void => {
    this.queue({ snap: true });
  };

  readonly #onCompositionStart = (): void => {
    this.#composing = true;
    this.hide();
  };

  readonly #onCompositionEnd = (): void => {
    this.#composing = false;
    this.queue({ typing: true, snap: true });
  };
}
