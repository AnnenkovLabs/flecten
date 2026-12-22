/** The track runs from noon to noon, so a night is one unbroken stretch in its middle. */
const DAY = 1440;
const NOON = 720;
const STEP = 15;

/** Minutes from noon for a local `HH:MM`. */
export function offset(time: string) {
  return (Number(time.slice(0, 2)) * 60 + Number(time.slice(3)) + NOON) % DAY;
}
export function clock(minutes: number) {
  const at = (minutes + NOON) % DAY;
  return [Math.floor(at / 60), at % 60].map((part) => String(part).padStart(2, "0")).join(":");
}
/** The quarter hour under a point of the track, `share` being 0 at its start and 1 at its end. */
export function timeAt(share: number) {
  return clock(Math.min(DAY - STEP, Math.max(0, Math.round((share * DAY) / STEP) * STEP)));
}
export function shift(time: string, steps: number) {
  return clock((offset(time) + steps * STEP + DAY) % DAY);
}
export const share = (time: string) => offset(time) / DAY;
