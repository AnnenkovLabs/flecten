import { rm } from "node:fs/promises";

/** Windows keeps a folder busy for a moment after the last process that worked in it has ended. */
export async function removeFolder(path: string): Promise<void> {
  for (let left = 30; ; left -= 1) {
    try {
      return await rm(path, { recursive: true, force: true });
    } catch (error) {
      const code = (error as NodeJS.ErrnoException).code;
      if (left === 0 || (code !== "EBUSY" && code !== "EPERM")) throw error;
      await Bun.sleep(100);
    }
  }
}
