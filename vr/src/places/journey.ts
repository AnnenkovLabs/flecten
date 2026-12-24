/**
 * Going from one place to another: the door or the book moves, the view darkens, the work is done in the
 * dark, and the new place fades in. Nothing pops, and nothing moves when the work fails.
 */
export type Where = "hall" | "library" | "room";

export const DARKEN = 0.15;
export const LIGHTEN = 0.25;

export interface Trip {
  to: Where;
  /** Seconds the door or the book moves before the view darkens. */
  lead: number;
  /** Done in the dark. When it fails the person stays where they are. */
  job?: () => Promise<void>;
  failed?(error: unknown): void;
}

export interface Journey {
  readonly at: Where;
  readonly moving: boolean;
  /** False while another trip is under way. */
  go(trip: Trip): boolean;
  /** How dark the view is now, 0 to 1. */
  update(dt: number): number;
}

export function createJourney(effects: { arrive(to: Where): void; stayed(): void }): Journey {
  let at: Where = "room";
  let trip: Trip | undefined;
  let phase: "lead" | "darken" | "work" | "lighten" = "lead";
  let age = 0;
  let outcome: { error?: unknown; ok: boolean } | undefined;

  const next = (to: typeof phase): void => {
    phase = to;
    age = 0;
  };

  function work(current: Trip): void {
    next("work");
    outcome = undefined;
    Promise.resolve(current.job?.()).then(
      () => (outcome = { ok: true }),
      (error: unknown) => (outcome = { ok: false, error }),
    );
  }

  function settle(current: Trip, result: NonNullable<typeof outcome>): void {
    if (result.ok) {
      at = current.to;
      effects.arrive(at);
    } else {
      effects.stayed();
      current.failed?.(result.error);
    }
    next("lighten");
  }

  return {
    get at() {
      return at;
    },
    get moving() {
      return trip !== undefined;
    },
    go(wanted) {
      if (trip) return false;
      trip = wanted;
      next("lead");
      return true;
    },
    update(dt) {
      if (!trip) return 0;
      age += dt;
      if (phase === "lead") {
        if (age < trip.lead) return 0;
        next("darken");
      }
      if (phase === "darken") {
        if (age < DARKEN) return age / DARKEN;
        work(trip);
      }
      if (phase === "work") {
        if (!outcome) return 1;
        settle(trip, outcome);
        return 1;
      }
      const dark = 1 - age / LIGHTEN;
      if (dark > 0) return dark;
      trip = undefined;
      return 0;
    },
  };
}
