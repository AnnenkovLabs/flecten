// An honest guess at the energy a round costs, from how fast the hands and the head move.
import { Vector3 } from "three";
import type { Frame } from "../contracts";

// ponytail: one assumed body of 70 kg, and steps and squats only through the head; ask for the weight when the number has to be right.
const KILOS = 70;

/** Effort in MET from the summed speed of both hands and the up and sideways speed of the head, in m/s. */
export const met = (hands: number, head: number): number => Math.min(10, 1.5 + hands + 3.3 * head);

export function createBurn(): {
  reset(): void;
  update(frame: Frame): void;
  readonly calories: number;
} {
  const last = [new Vector3(), new Vector3(), new Vector3()];
  const now = new Vector3();
  let known = false;
  let hands = 0;
  let head = 0;
  let total = 0;
  return {
    reset() {
      known = false;
      hands = head = total = 0;
    },
    get calories() {
      return total;
    },
    update(frame) {
      const dt = frame.dt;
      if (dt <= 0) return;
      let swung = 0;
      for (let i = 0; i < 2; i++) {
        const hand = frame.hands[i]!;
        if (!hand.active) continue;
        now.setFromMatrixPosition(hand.grip);
        // Capped, so a lost and found controller is not a punch.
        if (known) swung += Math.min(6, now.distanceTo(last[i]!) / dt);
        last[i]!.copy(now);
      }
      const at = frame.head.position;
      const moved = known
        ? Math.min(1.5, Math.hypot(at.x - last[2]!.x, at.y - last[2]!.y) / dt)
        : 0;
      last[2]!.copy(at);
      known = true;
      const k = 1 - Math.exp(-dt / 0.2);
      hands += (swung - hands) * k;
      head += (moved - head) * k;
      total += (met(hands, head) * KILOS * dt) / 3600;
    },
  };
}
