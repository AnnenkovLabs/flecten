import { rm } from "node:fs/promises";

/** Windows keeps a folder busy for a moment after the last process that worked in it has ended. */
export async function removeFolder(path: string): Promise<void> {
  const began = performance.now();
  let shown = false;
  for (let left = 200; ; left -= 1) {
    try {
      await rm(path, { recursive: true, force: true });
      if (shown) console.log(`FREED ${path} after ${(performance.now() - began).toFixed(0)} ms`);
      return;
    } catch (error) {
      const code = (error as NodeJS.ErrnoException).code;
      if (!shown) {
        shown = true;
        console.log(`BUSY ${path} ${code}`);
        const query =
          "Get-CimInstance Win32_Process | Where-Object { $_.Name -match 'flecten|git|bun|node|powershell|cmd|conhost|sh' } | ForEach-Object { \"$($_.ProcessId) $($_.ParentProcessId) $($_.CreationDate.ToString('HH:mm:ss.fff')) $($_.CommandLine)\" }";
        const found = Bun.spawnSync(["powershell", "-NoProfile", "-Command", query]);
        console.log(found.stdout.toString());
      }
      if (left === 0 || (code !== "EBUSY" && code !== "EPERM")) throw error;
      await Bun.sleep(100);
    }
  }
}
