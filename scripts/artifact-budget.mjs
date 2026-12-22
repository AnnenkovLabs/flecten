import { extname } from "node:path";

// Electron, Bun and editor assets use 350 MiB. Flamewake on Linux x64 adds
// 20,647,554 bytes with ZIP Deflate level 6, rounded up to 20 MiB.
export const INSTALLER_BUDGET_BYTES = 370 * 1024 * 1024;
const INSTALLERS = new Set([".appimage", ".dmg", ".zip", ".exe"]);

export function checkArtifactSize(name, bytes) {
  if (!INSTALLERS.has(extname(name).toLowerCase())) return;
  if (!Number.isSafeInteger(bytes) || bytes < 0) throw new Error(`Invalid artifact size: ${name}`);
  if (bytes > INSTALLER_BUDGET_BYTES) {
    throw new Error(
      `${name} is ${(bytes / 1024 / 1024).toFixed(1)} MiB, above the 370 MiB installer budget. Remove unused package inputs or document a measured budget change.`,
    );
  }
}
