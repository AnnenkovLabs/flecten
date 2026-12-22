import { LinesSettingsSchema, type LinesState, LinesStateSchema } from "../../shared/lines";
import { rhythmOf } from "../lines/presence";
import { templates } from "../lines/templates";

/**
 * What `lines.state` answers for a profile that has never used Lines, so asking creates no home
 * and starts no runtime. The first command that needs the home opens it.
 */
export function emptyLinesState() {
  const state: LinesState = LinesStateSchema.parse({
    settings: LinesSettingsSchema.parse({}),
    paused: false,
    lines: [],
    rhythm: rhythmOf([], Date.now()),
    presence: { state: "around", device: null, lastActiveAt: null, expectedBackAt: null },
    inbox: [],
    templates: [],
    plugins: [],
  });
  // The runtime adds the full templates and the snoozes after validation too.
  return { ...state, templates, snoozes: [] };
}
