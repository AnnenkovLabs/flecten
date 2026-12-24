/** Width of the right panel, measured against the room it shares with the conversation. */
export const PANEL_MIN_WIDTH = 340;
export const PANEL_MAX_SHARE = 0.6;
export const CHAT_MIN_WIDTH = 380;
export const PANEL_WIDTH_KEY = "flecten.inspector-width";

export function panelMaxWidth(room: number): number {
  const max = Math.min(room * PANEL_MAX_SHARE, room - CHAT_MIN_WIDTH);
  return Math.max(PANEL_MIN_WIDTH, Math.floor(max));
}

export function clampPanelWidth(value: number, room: number): number {
  return Math.min(panelMaxWidth(room), Math.max(PANEL_MIN_WIDTH, Math.round(value)));
}
