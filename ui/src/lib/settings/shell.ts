import type { TerminalProfile } from "../../../../shared/terminal";
import { t } from "../i18n.svelte";

export const SYSTEM_DEFAULT_SHELL = "";
export const CUSTOM_SHELL = "__custom__";

export interface ShellSelectOption {
  value: string;
  label: string;
  detail?: string;
  mono?: boolean;
}

function sameShellPath(left: string, right: string): boolean {
  if (left === right) return true;
  if (left.includes("\\") || right.includes("\\")) {
    return left.toLowerCase() === right.toLowerCase();
  }
  return false;
}

export function defaultShellProfile(
  profiles: readonly TerminalProfile[],
): TerminalProfile | undefined {
  return profiles.find((profile) => profile.isDefault) ?? profiles[0];
}

export function matchShellProfile(
  configured: string | undefined,
  profiles: readonly TerminalProfile[],
): TerminalProfile | undefined {
  const trimmed = configured?.trim();
  if (!trimmed) return undefined;
  return profiles.find((profile) => sameShellPath(profile.shell, trimmed));
}

export function isCustomShellValue(
  configured: string | undefined,
  profiles: readonly TerminalProfile[],
): boolean {
  const trimmed = configured?.trim();
  if (!trimmed) return false;
  return matchShellProfile(trimmed, profiles) === undefined;
}

export function shellSelectValue(
  configured: string | undefined,
  profiles: readonly TerminalProfile[],
  customOpen: boolean,
): string {
  if (customOpen) return CUSTOM_SHELL;
  const trimmed = configured?.trim();
  if (!trimmed) return SYSTEM_DEFAULT_SHELL;
  const matched = matchShellProfile(trimmed, profiles);
  return matched ? matched.shell : CUSTOM_SHELL;
}

export function shellSelectOptions(profiles: readonly TerminalProfile[]): ShellSelectOption[] {
  const fallback = defaultShellProfile(profiles);
  return [
    {
      value: SYSTEM_DEFAULT_SHELL,
      label: t("System default"),
      ...(fallback ? { detail: fallback.shell, mono: true } : {}),
    },
    ...profiles.map((profile) => ({
      value: profile.shell,
      label: profile.label,
      detail: profile.shell,
      mono: true,
    })),
    {
      value: CUSTOM_SHELL,
      label: t("Custom path"),
    },
  ];
}

export function shellRowDescription(
  configured: string | undefined,
  profiles: readonly TerminalProfile[],
  customOpen: boolean,
): string {
  if (customOpen || isCustomShellValue(configured, profiles)) {
    return t("Enter a shell name on PATH or a full executable path.");
  }
  const matched = matchShellProfile(configured, profiles);
  if (matched) return matched.shell;
  const fallback = defaultShellProfile(profiles);
  if (!fallback) return "";
  return t("Uses {0}", [`${fallback.label} (${fallback.shell})`]);
}

export function shellPlaceholder(profiles: readonly TerminalProfile[]): string {
  return defaultShellProfile(profiles)?.shell ?? "/bin/zsh";
}
