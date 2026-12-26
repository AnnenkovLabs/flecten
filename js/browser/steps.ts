import type { BrowserHandoff } from "../../shared/browser";

/** One step of `browser_act`. The core has checked that the fields a step needs are there. */
export interface Step {
  do:
    | "click"
    | "fill"
    | "type"
    | "press"
    | "select"
    | "check"
    | "hover"
    | "drag"
    | "scroll"
    | "upload"
    | "wait"
    | "dialog"
    | "point"
    | "handoff";
  /** Element of the last outline. */
  ref?: string | undefined;
  text?: string | undefined;
  key?: string | undefined;
  options?: string[] | undefined;
  on?: boolean | undefined;
  to?: string | undefined;
  button?: "left" | "right" | "middle" | undefined;
  double?: boolean | undefined;
  keys?: ("Alt" | "Control" | "Meta" | "Shift")[] | undefined;
  by?: number | undefined;
  paths?: string[] | undefined;
  gone?: string | undefined;
  url?: string | undefined;
  ms?: number | undefined;
  x?: number | undefined;
  y?: number | undefined;
  accept?: boolean | undefined;
  ask?: BrowserHandoff["kind"] | undefined;
}
