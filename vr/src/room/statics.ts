import type { Atlas } from "./atlas";
import { Builder, type Static } from "./builder";
import { decor } from "./decor";
import { type DoorAt, doorFrame, doorLeaf } from "./door";
import { fireplace } from "./fireplace";
import { holiday } from "./holiday";
import { DOOR_AT } from "./layout";
import { shelf } from "./shelf";
import { shell } from "./shell";
import { table } from "./table";

/** The door to the library, on the right wall. */
export const ROOM_DOOR: DoorAt = DOOR_AT;

/** Every unmoving thing, merged per material. The bake and the runtime both build from here. */
export function buildStatics(): { statics: Static[]; atlas: Atlas } {
  const builder = new Builder();
  shell(builder);
  fireplace(builder);
  holiday(builder);
  table(builder);
  shelf(builder);
  decor(builder);
  doorFrame(builder, ROOM_DOOR);
  doorLeaf(builder, ROOM_DOOR, 0x7d68a8, "leaf0");
  return builder.finish();
}
