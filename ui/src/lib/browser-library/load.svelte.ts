export const problemText = (problem: unknown): string =>
  problem instanceof Error ? problem.message : String(problem);

/** One thing read from the runtime: what is there, whether it is on its way, why it failed. */
export class Load<T> {
  value = $state.raw<T>();
  busy = $state(false);
  error = $state("");
  #turn = 0;
  readonly #read: () => Promise<T>;

  constructor(read: () => Promise<T>) {
    this.#read = read;
  }

  /** The latest call wins; what was read before stays visible meanwhile. */
  async load(): Promise<void> {
    const turn = ++this.#turn;
    this.busy = true;
    this.error = "";
    try {
      const value = await this.#read();
      if (turn === this.#turn) this.value = value;
    } catch (problem) {
      if (turn === this.#turn) this.error = problemText(problem);
    } finally {
      if (turn === this.#turn) this.busy = false;
    }
  }

  /** A change the person asked for; on success it is read again. */
  async change(work: () => Promise<unknown>): Promise<boolean> {
    this.busy = true;
    this.error = "";
    try {
      await work();
    } catch (problem) {
      this.error = problemText(problem);
      this.busy = false;
      return false;
    }
    await this.load();
    return true;
  }
}
