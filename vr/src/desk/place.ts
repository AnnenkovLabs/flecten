import type { Object3D } from "three";
import { SEAT_GAP, TABLE } from "../room/layout";
import { wrap } from "../surface";

/**
 * Stands a board of this height (mm) with its lower edge at its parent's origin, lifted by
 * `lift` metres and tipped back by `lean` radians.
 */
export function rest(board: Object3D, height: number, lean: number, lift = 0): void {
  const half = height / 2000;
  board.rotation.set(-lean, 0, 0);
  board.position.set(
    0,
    lift + half * Math.cos(lean) + 0.008 * Math.sin(lean),
    -half * Math.sin(lean),
  );
}

/** Where a seated person's head is, seen from the middle of the table top: the room's chair. */
const HEAD_Z = TABLE.halfD + SEAT_GAP;

/** Puts a board at a place on the table, level and turned to the person. */
export function face(board: Object3D, x: number, y: number, z: number): void {
  board.position.set(x, y, z);
  board.rotation.set(0, Math.atan2(-x, HEAD_Z - z), 0);
}

let ruler: CanvasRenderingContext2D | undefined;

/** How `text` breaks in this font, to size a board before it is painted. */
export function lines(text: string, font: string, width: number, limit?: number): string[] {
  ruler ??= document.createElement("canvas").getContext("2d")!;
  ruler.font = font;
  return wrap(ruler, text, width, limit);
}
