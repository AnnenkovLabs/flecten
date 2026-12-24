/** Work that must not hold up a frame, done a little at a time. */
export function createSlices() {
  const queue: Array<() => void> = [];
  let waiting: Array<() => void> = [];
  return {
    add(job: () => void): void {
      queue.push(job);
    },
    /** Resolves when everything queued so far has been done. */
    done(): Promise<void> {
      return queue.length ? new Promise((resolve) => waiting.push(resolve)) : Promise.resolve();
    },
    /** Once a frame: at least one job, and no new one after `budget` milliseconds. */
    run(budget = 5): void {
      const start = performance.now();
      while (queue.length) {
        queue.shift()!();
        if (performance.now() - start >= budget) return;
      }
      for (const resolve of waiting) resolve();
      waiting = [];
    },
  };
}
export type Slices = ReturnType<typeof createSlices>;
