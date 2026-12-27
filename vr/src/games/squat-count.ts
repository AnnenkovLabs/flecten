/** Counts squats from head height alone, so it works without controllers. */

export type SquatEvent = "down" | "rep" | "shallow";

export interface SquatCounter {
  /** Head height in metres now. */
  step(height: number, dt: number): SquatEvent | undefined;
  readonly count: number;
  readonly shallow: number;
}

export function createSquatCounter(standing: number): SquatCounter {
  // A fifth of the standing height is an honest half squat: about 0.33 m for eyes at 1.62 m.
  const needed = Math.max(0.26, standing * 0.2);
  let height = standing;
  let jumped = 0;
  let low = false;
  let held = 0;
  let deepest = 0;
  let since = 0;
  let count = 0;
  let shallow = 0;
  return {
    get count() {
      return count;
    },
    get shallow() {
      return shallow;
    },
    step(raw, dt) {
      // A jump of this size in one frame is a tracking glitch, unless the head stays there.
      if (Math.abs(raw - height) > 0.3 && dt < 0.05) {
        jumped += dt;
        if (jumped < 0.2) return undefined;
        height = raw;
      }
      jumped = 0;
      height += (raw - height) * (1 - Math.exp(-dt / 0.07));
      const drop = standing - height;
      since += dt;
      deepest = Math.max(deepest, drop);
      held = drop >= needed ? held + dt : 0;
      if (!low && held >= 0.12) {
        low = true;
        return "down";
      }
      if (drop > needed * 0.3) return undefined;
      const peak = deepest;
      deepest = 0;
      if (low) {
        low = false;
        if (since < 0.8) return undefined;
        since = 0;
        count++;
        return "rep";
      }
      if (peak > needed * 0.55) {
        shallow++;
        return "shallow";
      }
      return undefined;
    },
  };
}

/** For a chair: both arms up is one, counted on the way up. `step` takes how many hands are raised. */
export function createRaiseCounter(): SquatCounter {
  let raised = false;
  let since = 1;
  let count = 0;
  return {
    get count() {
      return count;
    },
    shallow: 0,
    step(hands, dt) {
      since += dt;
      if (hands === 0) raised = false;
      if (hands < 2 || raised || since < 0.8) return undefined;
      raised = true;
      since = 0;
      count++;
      return "rep";
    },
  };
}
