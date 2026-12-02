export function abortReason(signal: AbortSignal | undefined): unknown {
  return signal?.reason instanceof Error
    ? signal.reason
    : new DOMException("Aborted", "AbortError");
}

export function sleepAbortable(ms: number, signal: AbortSignal | undefined): Promise<void> {
  if (signal?.aborted) return Promise.reject(abortReason(signal));
  return new Promise((resolve, reject) => {
    const done = (): void => {
      signal?.removeEventListener("abort", onAbort);
      resolve();
    };
    const onAbort = (): void => {
      clearTimeout(timer);
      signal?.removeEventListener("abort", onAbort);
      reject(abortReason(signal));
    };
    const timer = setTimeout(done, ms);
    signal?.addEventListener("abort", onAbort, { once: true });
  });
}

export async function withRequestTimeout<T>(options: {
  timeoutMs: number;
  maxTotalTimeoutMs?: number | undefined;
  signal: AbortSignal | undefined;
  active: Set<AbortController>;
  onTimeoutError: (elapsedMs: number, cause: unknown) => Error;
  run: (signal: AbortSignal, resetTimer: () => void) => Promise<T>;
}): Promise<T> {
  const { timeoutMs, maxTotalTimeoutMs, signal, active, onTimeoutError, run } = options;
  const controller = new AbortController();
  const onAbort = (): void => controller.abort(abortReason(signal));
  if (signal?.aborted) controller.abort(abortReason(signal));
  else signal?.addEventListener("abort", onAbort, { once: true });
  active.add(controller);

  const startedAt = Date.now();
  const deadline =
    maxTotalTimeoutMs === undefined
      ? undefined
      : startedAt + Math.max(timeoutMs, maxTotalTimeoutMs);
  let timedOut = false;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const triggerTimeout = (): void => {
    timedOut = true;
    controller.abort(new DOMException("MCP request timed out", "TimeoutError"));
  };

  const arm = (): void => {
    if (timer !== undefined) clearTimeout(timer);
    if (controller.signal.aborted) return;
    const remaining =
      deadline === undefined ? timeoutMs : Math.min(timeoutMs, deadline - Date.now());
    if (remaining <= 0) {
      triggerTimeout();
      return;
    }
    timer = setTimeout(triggerTimeout, remaining);
  };

  arm();
  try {
    return await run(controller.signal, arm);
  } catch (error) {
    if (timedOut) {
      throw onTimeoutError(Date.now() - startedAt, error);
    }
    throw error;
  } finally {
    if (timer !== undefined) clearTimeout(timer);
    active.delete(controller);
    signal?.removeEventListener("abort", onAbort);
  }
}
