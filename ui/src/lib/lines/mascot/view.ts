import { type MascotView, SHEET } from "./gl";

/** One body unit in pixels per size pixel: the body fills about 1.8 units, so it fills the requested size. */
const UNIT = 0.55;

export interface MascotLayout {
  /** World half-extent shown. Large mascots show extra room above for the hop. */
  extent: number;
  /** CSS pixels of the whole canvas, bigger than the size so a hop and a squash never clip. */
  box: number;
  /** CSS pixels the canvas sticks out on every side. */
  pad: number;
  /** Large enough to breathe, hop and follow the pointer. */
  lively: boolean;
}

export function layoutFor(size: number): MascotLayout {
  const lively = size >= 36;
  const extent = lively ? 1.6 : 1.2;
  const box = Math.round(size * UNIT * 2 * extent);
  return { extent, box, pad: (box - size) / 2, lively };
}

/** How to render a mascot of this size: supersampled, with fibres only where they can be seen. */
export function viewFor(size: number, dpr: number): { view: MascotView; backing: number } {
  const { extent, box } = layoutFor(size);
  const backing = Math.max(8, Math.round(box * dpr));
  const supersample = size <= 24 ? 3 : 2;
  const px = Math.min(SHEET, backing * supersample);
  return {
    backing,
    view: {
      px,
      extent,
      detail: size <= 24 ? 0 : size <= 36 ? 0.45 : 1,
      eyeBoost: size <= 20 ? 1.75 : size <= 24 ? 1.55 : size <= 36 ? 1.2 : 1,
    },
  };
}
