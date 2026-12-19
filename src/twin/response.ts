import { parseModelJson } from "../util/model-json";

/** Invalid or truncated JSON must never become a saved preference or verdict. */
export function twinResponse(text: string): unknown {
  try {
    return parseModelJson(text);
  } catch {
    throw new Error("Twin returned invalid JSON. Retry the request; the profile was not changed.");
  }
}
