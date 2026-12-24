import { untrack } from "svelte";
import type { Attachment } from "svelte/attachments";
import type { IconName } from "./icons";

const OPEN_MS = 300;
/** Long enough to cross the gap between rows and to reach the card itself. */
const CLOSE_MS = 180;

export interface TaskCardFact {
  icon?: IconName;
  color?: string;
  text: string;
}

export interface TaskCardInfo {
  title: string;
  meta: string;
  time: string;
  facts: TaskCardFact[];
}

/** One card beside the sidebar describes whichever chat row the pointer or keyboard is on. */
class TaskCard {
  open = $state(false);
  row = $state.raw<HTMLElement>();
  info = $state.raw<() => TaskCardInfo>();
  /** It moved from one row to another while open: 1 down, -1 up, 0 for a fresh opening. */
  travel = $state(0);
  private timer: ReturnType<typeof setTimeout> | undefined;

  readonly keep = (): void => clearTimeout(this.timer);

  readonly hide = (): void => {
    this.keep();
    this.open = false;
  };

  readonly leave = (): void => {
    this.keep();
    this.timer = setTimeout(this.hide, CLOSE_MS);
  };

  private show(row: HTMLElement, info: () => TaskCardInfo): void {
    this.keep();
    if (
      document.querySelector(
        'dialog[open], :popover-open:not([role="tooltip"]), .lh-slash-menu:not([inert])',
      )
    )
      return;
    if (this.open && row !== this.row) {
      const from = this.row?.getBoundingClientRect().top ?? 0;
      this.travel = row.getBoundingClientRect().top < from ? -1 : 1;
    } else if (!this.open) this.travel = 0;
    this.row = row;
    this.info = info;
    this.open = true;
  }

  /** Put on a chat row; `info` is read live while the card describes it. */
  describe(info: () => TaskCardInfo): Attachment<HTMLElement> {
    return (row) => {
      const enter = (event: PointerEvent): void => {
        if (event.pointerType === "touch") return;
        this.keep();
        if (this.open) this.show(row, info);
        else this.timer = setTimeout(() => this.show(row, info), OPEN_MS);
      };
      const focus = (event: FocusEvent): void => {
        if (document.documentElement.dataset.focusNavigation === "pointer") return;
        if (event.target instanceof Element && event.target.matches(".task-row:focus-visible"))
          this.show(row, info);
      };
      row.addEventListener("pointerenter", enter);
      row.addEventListener("pointerleave", this.leave);
      row.addEventListener("focusin", focus);
      row.addEventListener("focusout", this.leave);
      return () => {
        row.removeEventListener("pointerenter", enter);
        row.removeEventListener("pointerleave", this.leave);
        row.removeEventListener("focusin", focus);
        row.removeEventListener("focusout", this.leave);
        if (untrack(() => this.row) !== row) return;
        // The row is gone, its last words stay for the closing fade.
        const last = untrack(info);
        this.info = () => last;
        this.hide();
      };
    };
  }
}

export const taskCard = new TaskCard();
