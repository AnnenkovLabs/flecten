import type {
  BrowserExtension,
  BrowserLibraryCommand,
  BrowserLibraryReply,
  ExtensionBuild,
  ExtensionOffer,
} from "../../../../shared/browser-library";
import { permissionText } from "./permissions";

export type Mode = ExtensionBuild["mode"];
export type Target = "both" | Mode;

/** Chrome runs `devtools`, Firefox runs `browse`. These are names, the same in every language. */
export const BROWSERS: Record<Mode, string> = { devtools: "Chrome", browse: "Firefox" };

export const modesOf = (target: Target): Mode[] =>
  target === "both" ? ["browse", "devtools"] : [target];

export const missingMode = (extension: BrowserExtension): Mode | undefined =>
  modesOf("both").find((mode) => !extension.builds.some((build) => build.mode === mode));

/**
 * The install command for a choice. `other` is the second package the person settled on; without it
 * a browser the offer has no build for cannot be installed, and the answer is undefined.
 */
export function installPlan(
  offer: ExtensionOffer,
  target: Target,
  other: string,
): { modes: Mode[]; other?: string } | undefined {
  const modes = modesOf(target);
  if (modes.every((mode) => offer.extension.builds.some((build) => build.mode === mode)))
    return { modes };
  const chosen = other.trim();
  return chosen ? { modes, other: chosen } : undefined;
}

/** Packages that ask for the same are named once. */
export function permissionGroups(
  builds: readonly ExtensionBuild[],
): { modes: Mode[]; permissions: string[] }[] {
  const groups: { modes: Mode[]; permissions: string[] }[] = [];
  for (const { mode, permissions: asked } of builds) {
    const permissions = [...new Set(asked.map(permissionText))];
    const same = groups.find(
      (group) =>
        group.permissions.length === permissions.length &&
        group.permissions.every((line) => permissions.includes(line)),
    );
    if (same) same.modes.push(mode);
    else groups.push({ modes: [mode], permissions });
  }
  return groups;
}

/** A build that did not make it while the other did, and what sends it again. */
export interface Failure {
  mode: Mode;
  reason: string;
  /** The build was there before, so it is the update that failed. */
  updating: boolean;
  again?: BrowserLibraryCommand;
}

/** `other` is the package that was asked for in the missing browser. */
export function failureOf(reply: BrowserLibraryReply, other?: string): Failure | undefined {
  const { extension, failedBuild } = reply;
  if (!extension || !failedBuild) return undefined;
  const updating = extension.builds.some((build) => build.mode === failedBuild.mode);
  const again: BrowserLibraryCommand | undefined = updating
    ? { action: "extensions.update", id: extension.id }
    : other
      ? { action: "extensions.pair", id: extension.id, other }
      : undefined;
  return { ...failedBuild, updating, ...(again ? { again } : {}) };
}
