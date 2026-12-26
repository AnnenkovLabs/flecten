import { rm } from "node:fs/promises";

/** Windows keeps files busy for a moment after the last process that used them has ended. */
export async function onceFree<T>(work: () => Promise<T>): Promise<T> {
  for (let left = 100; ; left -= 1) {
    try {
      return await work();
    } catch (error) {
      const code = (error as NodeJS.ErrnoException).code;
      if (left === 0 || (code !== "EBUSY" && code !== "EPERM")) throw error;
      await Bun.sleep(100);
    }
  }
}

export const removeFolder = (path: string): Promise<void> =>
  onceFree(() => rm(path, { recursive: true, force: true }));
