import { accessSync, constants, statfsSync, statSync } from "node:fs";
import { dirname, resolve } from "node:path";

function writable(folder) {
  try {
    accessSync(folder, constants.W_OK | constants.X_OK);
    return true;
  } catch {
    return false;
  }
}

/**
 * Why this copy of the app cannot take a downloaded update: a key of `messageCopy`, or null.
 * electron-updater removes the old AppImage before it moves the new one into its place, so a move
 * that fails leaves no app at all.
 */
export function installProblem({
  platform = process.platform,
  appImage = process.env.APPIMAGE,
  installer,
  inApplications,
  execPath = process.execPath,
  stat = statSync,
  statfs = statfsSync,
}) {
  if (platform === "linux" && appImage) {
    const folder = dirname(appImage);
    if (!writable(folder)) return "updateNotWritable";
    if (!installer) return null;
    const file = stat(installer, { throwIfNoEntry: false });
    // A move inside one file system takes no room.
    if (!file || file.dev === stat(folder).dev) return null;
    const { bavail, bsize } = statfs(folder);
    return bavail * bsize < file.size ? "updateNoRoom" : null;
  }
  // A disk image and the copy macOS makes of a quarantined app are read-only.
  if (platform === "darwin" && inApplications === false && !writable(resolve(execPath, "../../../..")))
    return "updateMoveToApplications";
  return null;
}
