import { availableParallelism, cpus, freemem, totalmem } from "node:os";
import type { ComputerLoad } from "../../shared/computers";

/** How often the load is read, and so how often a change of it is told at most. */
const EVERY_MS = 15_000;
/** The first load needs two samples of the CPU a moment apart. */
const FIRST_MS = 250;
const STEP = 0.05;

function ticks() {
  let idle = 0;
  let total = 0;
  for (const { times } of cpus()) {
    idle += times.idle;
    total += times.user + times.nice + times.sys + times.idle + times.irq;
  }
  return { idle, total };
}

const share = (value: number) => Math.min(1, Math.max(0, value));

/**
 * Reads the load of this computer shortly after the start and then every 15 s, telling it when it
 * moved by more than a little. `tick` runs with every read. Returns how to stop.
 */
export function watchLoad(
  running: () => number,
  moved: (load: ComputerLoad) => void,
  tick: () => void = () => {},
) {
  let before = ticks();
  let told: ComputerLoad | undefined;
  const read = () => {
    const now = ticks();
    const total = now.total - before.total;
    const load = {
      cores: availableParallelism(),
      cpu: total > 0 ? share(1 - (now.idle - before.idle) / total) : 0,
      // ponytail: free memory on macOS leaves out what the system would give back; read vm_stat there.
      memory: share(freemem() / totalmem()),
      running: running(),
    };
    before = now;
    if (
      !told ||
      told.running !== load.running ||
      Math.abs(told.cpu - load.cpu) > STEP ||
      Math.abs(told.memory - load.memory) > STEP
    ) {
      told = load;
      moved(load);
    }
    tick();
  };
  const first = setTimeout(read, FIRST_MS);
  const next = setInterval(read, EVERY_MS);
  return () => {
    clearTimeout(first);
    clearInterval(next);
  };
}
