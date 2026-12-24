import type { Atlas } from "./atlas";
import { Builder, type Static } from "./builder";
import { decor } from "./decor";
import { fireplace } from "./fireplace";
import { holiday } from "./holiday";
import { shelf } from "./shelf";
import { shell } from "./shell";
import { table } from "./table";

/** Every unmoving thing, merged per material. The bake and the runtime both build from here. */
export function buildStatics(): { statics: Static[]; atlas: Atlas } {
  const builder = new Builder();
  shell(builder);
  fireplace(builder);
  holiday(builder);
  table(builder);
  shelf(builder);
  decor(builder);
  return builder.finish();
}
