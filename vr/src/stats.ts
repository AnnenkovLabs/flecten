import type { WebGLRenderer } from "three";

export interface Second {
  fps: number;
  worstMs: number;
  /** As renderer.info counts them: both eyes and the shadow pass. */
  calls: number;
  triangles: number;
}

/** One sample a second, one posted line every ten. */
export function createStats(renderer: WebGLRenderer): {
  latest?: Second;
  frame(now: number): void;
} {
  let last = 0;
  let from = 0;
  let frames = 0;
  let worst = 0;
  const seconds: Second[] = [];
  const stats: { latest?: Second; frame(now: number): void } = {
    frame(now) {
      if (!last) last = from = now;
      worst = Math.max(worst, now - last);
      last = now;
      frames++;
      if (now - from < 1000) return;
      stats.latest = {
        fps: Math.round((frames * 10000) / (now - from)) / 10,
        worstMs: Math.round(worst * 10) / 10,
        calls: renderer.info.render.calls,
        triangles: renderer.info.render.triangles,
      };
      seconds.push(stats.latest);
      from = now;
      frames = worst = 0;
      if (seconds.length < 10) return;
      const body = JSON.stringify({
        at: new Date().toISOString(),
        xr: renderer.xr.isPresenting,
        seconds: seconds.splice(0),
      });
      // Only the dev server has somewhere to put them.
      if (import.meta.env.DEV) fetch("/stats", { method: "POST", body }).catch(() => {});
    },
  };
  return stats;
}
