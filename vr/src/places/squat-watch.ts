/** Ten squats in a library put the whip into the rooms of its project: counts them for whoever stands there. */
import { createSquatCounter, type SquatCounter } from "../games/squat-count";

export const SQUATS = 10;
/** So much higher for so long means the person has stood up, not that they bob. */
const HIGHER = 0.06;
const STOOD = 0.4;

export function createSquatWatch() {
  let counter: SquatCounter | undefined;
  let tall = 0;
  let above = 0;
  let done = 0;
  const stand = (height: number): void => {
    tall = height;
    above = 0;
    counter = createSquatCounter(height);
  };
  return {
    reset(): void {
      counter = undefined;
      done = 0;
    },
    /** How many are done, when one more has just been finished. */
    update(height: number, dt: number): number | undefined {
      above = height > tall + HIGHER ? above + dt : 0;
      if (!counter || above > STOOD) stand(height);
      return counter?.step(height, dt) === "rep" ? ++done : undefined;
    },
  };
}
