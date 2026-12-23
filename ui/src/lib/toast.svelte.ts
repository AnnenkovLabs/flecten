import {
  pushToast,
  type ToastAction,
  type ToastItem,
  type ToastTone,
  toastDuration,
} from "./toast-stack";

/** Temporary notices pause while being read; task failures also remain in the thread. */
class ToastState {
  items = $state<ToastItem[]>([]);
  #next = 1;
  readonly #holds = new Set<symbol>();
  readonly #timers = new Map<number, ReturnType<typeof setTimeout>>();

  show(text: string, action?: ToastAction): void {
    this.#push(text, "info", action);
  }

  /** Errors get six seconds and remain dismissible immediately. */
  error(text: string): void {
    this.#push(text, "error");
  }

  dismiss(id: number): void {
    this.#stop(id);
    this.items = this.items.filter((item) => item.id !== id);
  }

  hold(source: symbol, active: boolean): void {
    const wasHeld = this.#holds.size > 0;
    if (active) this.#holds.add(source);
    else this.#holds.delete(source);
    if (wasHeld === this.#holds.size > 0) return;
    if (wasHeld) for (const item of this.items) this.#schedule(item);
    else for (const id of this.#timers.keys()) this.#stop(id);
  }

  dispose(): void {
    this.#holds.clear();
    for (const id of this.#timers.keys()) this.#stop(id);
  }

  #push(text: string, tone: ToastTone, action?: ToastAction): void {
    const item = { id: this.#next, text, tone, ...(action ? { action } : {}) };
    const { items, shown, dropped } = pushToast(this.items, item);
    if (shown.id === this.#next) this.#next += 1;
    for (const id of dropped) this.#stop(id);
    this.items = items;
    this.#schedule(shown);
  }

  #schedule(item: ToastItem): void {
    this.#stop(item.id);
    if (this.#holds.size > 0) return;
    this.#timers.set(
      item.id,
      setTimeout(() => this.dismiss(item.id), toastDuration(item)),
    );
  }

  #stop(id: number): void {
    clearTimeout(this.#timers.get(id));
    this.#timers.delete(id);
  }
}

export const toast = new ToastState();
