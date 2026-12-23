/** Width of the right panel: its limits and default for a viewport. */
export const PANEL_MIN_WIDTH = 340;
export const PANEL_MAX_WIDTH = 860;
export const PANEL_WIDTH_KEY = "flecten.inspector-width";

export function panelMaxWidth(viewport: number): number {
  const available = Math.floor(viewport) - 270 - 380;
  return Math.max(PANEL_MIN_WIDTH, Math.min(PANEL_MAX_WIDTH, available));
}

export function clampPanelWidth(value: number, viewport: number): number {
  const max = panelMaxWidth(viewport);
  if (!Number.isFinite(value)) return Math.round((PANEL_MIN_WIDTH + max) / 2);
  return Math.min(max, Math.max(PANEL_MIN_WIDTH, Math.round(value)));
}

export function defaultPanelWidth(viewport: number): number {
  return clampPanelWidth(Math.min(720, Math.max(460, viewport * 0.4)), viewport);
}
