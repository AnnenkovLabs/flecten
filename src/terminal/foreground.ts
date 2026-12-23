import { readFileSync } from "node:fs";
import { parseProcStatTpgid } from "./input-wait";

/**
 * Whether something other than the shell holds its terminal. Undefined where that cannot be
 * told (Windows, a shell that is gone); callers then must not type into it.
 */
export function programRunning(shellPid: number | undefined): boolean | undefined {
  if (shellPid === undefined) return undefined;
  if (process.platform === "linux") {
    try {
      const stat = parseProcStatTpgid(readFileSync(`/proc/${shellPid}/stat`, "utf8"));
      return stat && stat.tpgid > 0 ? stat.tpgid !== stat.pgrp : undefined;
    } catch {
      return undefined;
    }
  }
  if (process.platform !== "darwin") return undefined;
  const ps = Bun.spawnSync(["ps", "-o", "pgid=,tpgid=", "-p", String(shellPid)], {
    timeout: 2000,
  });
  const [pgrp, tpgid] = ps.stdout.toString().trim().split(" ").filter(Boolean).map(Number);
  return pgrp && tpgid && tpgid > 0 ? tpgid !== pgrp : undefined;
}
