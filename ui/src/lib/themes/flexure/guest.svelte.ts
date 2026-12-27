/**
 * A seat in the sidebar for a part of another place: the files of the IDE, the pages of Atlas.
 * The part stays where its component drew it until the seat exists, and goes back when it is gone.
 */
export class GuestSeat {
  #seat = $state.raw<HTMLElement>();

  /** Attachment for the element in the sidebar. */
  offer = (node: HTMLElement): (() => void) => {
    this.#seat = node;
    return () => {
      if (this.#seat === node) this.#seat = undefined;
    };
  };

  /** Attachment for the part that sits there. */
  take = (part: HTMLElement): (() => void) | undefined => {
    const seat = this.#seat;
    if (!seat) return undefined;
    const home = document.createComment("");
    part.before(home);
    seat.append(part);
    return () => {
      // A part its component has already removed is no longer in the seat and must not come back.
      if (seat.contains(part)) home.replaceWith(part);
      else home.remove();
    };
  };

  get offered(): boolean {
    return this.#seat !== undefined;
  }
}

/** In the header, beside the mark. */
export const headSeat = new GuestSeat();
/** Under the header, where the chats are. */
export const listSeat = new GuestSeat();
/** Over the foot. */
export const updateSeat = new GuestSeat();
