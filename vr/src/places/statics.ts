/** Every place that has a bake: how its still things are built and what lights them. */
import type { Atlas } from "../room/atlas";
import type { Static } from "../room/builder";
import { buildStatics } from "../room/statics";
import { HALL_LIGHTS, hallStatics } from "./hall-statics";
import { LIBRARY_LIGHTS, libraryStatics } from "./library-statics";

/** A lamp of the hall or the library. Layer 0 burns steadily, layer 1 is the lanterns and candles. */
export interface PointLight {
  at: readonly [number, number, number];
  color: readonly [number, number, number];
  layer: 0 | 1;
  /** Squared metres: nothing is lit brighter than from this near. */
  floor: number;
  radius: number;
  rays: number;
  /** One of many like it. */
  small?: boolean;
}

interface Place {
  build(): { statics: Static[]; atlas: Atlas };
  /** Without them the room's own emitters light it. */
  lights?: readonly PointLight[];
}

export const PLACES = {
  room: { build: buildStatics } as Place,
  hall: { build: hallStatics, lights: HALL_LIGHTS },
  library: { build: libraryStatics, lights: LIBRARY_LIGHTS },
} satisfies Record<string, Place>;
export type PlaceName = keyof typeof PLACES;
