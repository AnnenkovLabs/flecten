/** Five things to find in the room. Each answers every time, by hand or by pointing from the chair. */
import { Group } from "three";
import type { Touchable } from "../contracts";
import { createBauble, createCuckoo, createStocking } from "./hidden";

export const SECRETS = ["cat", "globe", "stocking", "bauble", "clock"] as const;
/** Seconds of stroking before the cat counts as found. */
const PETTING = 2;

export function createSecrets(globe: Touchable, cat: Touchable) {
  const listeners = new Set<(id: string) => void>();
  const found = (id: (typeof SECRETS)[number]): void => {
    for (const listener of listeners) listener(id);
  };
  let purred = false;
  const stirred: Touchable = {
    ...globe,
    press(hand, at) {
      globe.press?.(hand, at);
      found("globe");
    },
  };
  const petted: Touchable = {
    ...cat,
    hold(hand, held) {
      cat.hold?.(hand, held);
      if (held < PETTING || purred) return;
      purred = true;
      found("cat");
    },
    release(hand) {
      purred = false;
      cat.release?.(hand);
    },
  };
  const hidden = [
    createStocking(() => found("stocking")),
    createBauble(() => found("bauble")),
    createCuckoo(() => found("clock")),
  ];
  const group = new Group();
  group.add(...hidden.map((thing) => thing.group));
  return {
    group,
    touchables: [stirred, petted, ...hidden.map((thing) => thing.touchable)],
    on(listener: (id: string) => void): () => void {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    update(dt: number): void {
      for (const thing of hidden) thing.update(dt);
    },
  };
}
