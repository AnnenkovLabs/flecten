/**
 * A new request that waits for ten squats. It is sent once, when the round is over,
 * finished or not: stopping the squats never loses it.
 */
export function createGate(
  round: () => Promise<unknown>,
  send: (text: string, voiced: boolean) => void,
) {
  let held: { text: string; voiced: boolean } | undefined;
  const release = (): void => {
    const next = held;
    held = undefined;
    if (next) send(next.text, next.voiced);
  };
  return {
    get held(): string | undefined {
      return held?.text;
    },
    /** A sentence said during the squats joins the request instead of starting a second round. */
    add(text: string, voiced: boolean): void {
      if (held) {
        held = { text: `${held.text}\n${text}`, voiced };
        return;
      }
      held = { text, voiced };
      void (async () => round())().then(release, release);
    },
    /** A word of the held request was fixed. */
    replace(text: string): void {
      if (held) held.text = text;
    },
  };
}

const SQUATS = "vr.squats";

/** The switch "squats before each request", kept in the headset; off until turned on. */
export const squats = {
  get: (): boolean => globalThis.localStorage?.getItem(SQUATS) === "on",
  set: (on: boolean): void => globalThis.localStorage?.setItem(SQUATS, on ? "on" : "off"),
};
