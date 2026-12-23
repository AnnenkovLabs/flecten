/**
 * The first call of a destructive tool only shows what it would do; the same call again does it,
 * and the approval in between can name it, because `risk()` is synchronous and cannot look it up.
 * Without that approval step nothing is ever done.
 */
export function confirmations<Plan>() {
  const waiting = new Map<string, { plan: Plan; named: boolean }>();
  return {
    offer(key: string, plan: Plan): void {
      waiting.set(key, { plan, named: false });
    },
    /** For `risk()`: the plan this approval is about to name. */
    name(key: string): Plan | undefined {
      const entry = waiting.get(key);
      if (entry) entry.named = true;
      return entry?.plan;
    },
    /** For `execute()`: the named plan, once. */
    take(key: string): Plan | undefined {
      const entry = waiting.get(key);
      if (!entry?.named) return undefined;
      waiting.delete(key);
      return entry.plan;
    },
  };
}

/** Tools are built anew for every registry; what has to outlive that is kept by the app's host. */
export function perHost<T>(make: () => T): (host: object) => T {
  const kept = new WeakMap<object, T>();
  return (host) => {
    let value = kept.get(host);
    if (value === undefined) {
      value = make();
      kept.set(host, value);
    }
    return value;
  };
}
