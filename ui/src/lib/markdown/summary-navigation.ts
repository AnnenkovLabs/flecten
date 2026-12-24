import { z } from "zod";
import { t } from "../i18n.svelte";
import { SETTINGS_SECTIONS, type SettingsSectionId } from "../settings/sections";
import type { TabId } from "../types";

export type SummaryDestination =
  | { kind: "settings"; section: SettingsSectionId }
  | { kind: "panel"; panel: "thread" | TabId }
  | { kind: "file"; path: string; line?: number }
  | { kind: "models" };

const panels = {
  thread: true,
  changes: true,
  git: true,
  pull: true,
  history: true,
  terminal: true,
  browser: true,
} satisfies Record<"thread" | TabId, true>;
const fileSchema = z
  .object({
    path: z
      .string()
      .min(1)
      .max(4000)
      .refine((path) => !path.includes("\0")),
    line: z.coerce.number().int().min(1).max(1_000_000).optional(),
  })
  .strict();

/** Human-readable localized label for a validated `flecten://` navigation destination. */
export function formatSummaryDestinationLabel(destination: SummaryDestination): string {
  if (destination.kind === "settings") {
    const section = SETTINGS_SECTIONS.find((entry) => entry.id === destination.section);
    return section ? `${t("Settings")} \u203A ${section.label}` : t("Settings");
  }
  if (destination.kind === "models") return t("Models");
  if (destination.kind === "panel") {
    if (destination.panel === "changes") return t("Changes");
    if (destination.panel === "pull") return t("Pull request");
    if (destination.panel === "history") return t("History");
    if (destination.panel === "terminal") return t("Terminal");
    if (destination.panel === "browser") return t("Browser");
    return t("Thread");
  }
  return destination.line !== undefined
    ? `${destination.path}:${destination.line}`
    : destination.path;
}

/** Only UI destinations are accepted. File access still uses the existing bounded viewer. */
export function parseSummaryDestination(value: string): SummaryDestination | null {
  if (value.length > 4000) return null;
  try {
    const url = new URL(value);
    if (url.protocol !== "flecten:" || url.username || url.password || url.port || url.hash)
      return null;
    const parameters = [...url.searchParams];
    if (url.hostname === "file") {
      if (url.pathname && url.pathname !== "/") return null;
      if (new Set(parameters.map(([key]) => key)).size !== parameters.length) return null;
      const file = fileSchema.safeParse(Object.fromEntries(parameters));
      if (!file.success) return null;
      return {
        kind: "file",
        path: file.data.path,
        ...(file.data.line === undefined ? {} : { line: file.data.line }),
      };
    }
    if (parameters.length > 0) return null;
    if (url.hostname === "settings") {
      if (url.pathname === "/sandbox") return { kind: "settings", section: "permissions" };
      const section = SETTINGS_SECTIONS.find((entry) => url.pathname === `/${entry.id}`);
      return section ? { kind: "settings", section: section.id } : null;
    }
    if (url.hostname === "panel") {
      const panel = url.pathname.slice(1);
      const resolved = panel === "worker" ? "thread" : panel;
      return Object.hasOwn(panels, resolved)
        ? { kind: "panel", panel: resolved as "thread" | TabId }
        : null;
    }
    if (url.hostname === "models" && (url.pathname === "" || url.pathname === "/"))
      return { kind: "models" };
  } catch {
    /* A malformed link has no action. */
  }
  return null;
}
