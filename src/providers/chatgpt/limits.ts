import { z } from "zod";
import type { ChatGptWindow } from "../../../shared/chatgpt";
import type { LimitKind } from "../limit-windows";

export interface AccountLimit {
  windows: ChatGptWindow[];
  limited?: { until: number; kind: LimitKind } | undefined;
}

export function windowKind(minutes: number): LimitKind {
  return minutes >= 1_440 ? "weekly" : "five_hour";
}

function window(used: number, minutes: number, resetAt: number | undefined): ChatGptWindow {
  return {
    minutes,
    usedPercent: Math.min(100, Math.max(0, used)),
    ...(resetAt === undefined ? {} : { resetAt }),
  };
}

const shortestFirst = (windows: ChatGptWindow[]) =>
  windows.sort((left, right) => left.minutes - right.minutes);

/** The `x-codex-primary-*` and `x-codex-secondary-*` response headers. */
export function windowsFromHeaders(headers: Headers): ChatGptWindow[] {
  const number = (name: string): number | undefined => {
    const value = Number(headers.get(name) ?? Number.NaN);
    return Number.isFinite(value) ? value : undefined;
  };
  return shortestFirst(
    ["primary", "secondary"].flatMap((which) => {
      const used = number(`x-codex-${which}-used-percent`);
      const minutes = Math.round(number(`x-codex-${which}-window-minutes`) ?? 0);
      const reset = number(`x-codex-${which}-reset-at`);
      if (used === undefined || minutes <= 0) return [];
      return [window(used, minutes, reset ? reset * 1_000 : undefined)];
    }),
  );
}

const UsageWindow = z.object({
  used_percent: z.number(),
  limit_window_seconds: z.number().positive(),
  reset_after_seconds: z.number().nullish(),
  reset_at: z.number().nullish(),
});
export const UsageSchema = z.object({
  rate_limit: z
    .object({
      allowed: z.boolean().optional(),
      limit_reached: z.boolean().optional(),
      primary_window: UsageWindow.nullish(),
      secondary_window: UsageWindow.nullish(),
    })
    .nullish(),
});

/** The `wham/usage` answer as windows, plus the limit it says is in force. */
export function readUsageLimit(payload: unknown, now: number): AccountLimit | undefined {
  const limit = UsageSchema.parse(payload).rate_limit;
  if (!limit) return undefined;
  const windows = shortestFirst(
    [limit.primary_window, limit.secondary_window].flatMap((entry) => {
      if (!entry) return [];
      const resetAt = entry.reset_at
        ? entry.reset_at * 1_000
        : entry.reset_after_seconds != null
          ? now + entry.reset_after_seconds * 1_000
          : undefined;
      const minutes = Math.max(1, Math.round(entry.limit_window_seconds / 60));
      return [window(entry.used_percent, minutes, resetAt)];
    }),
  );
  if (!limit.limit_reached && limit.allowed !== false) return { windows };
  // The account is free again when the last of its full windows resets.
  const full = windows
    .filter((entry) => entry.usedPercent >= 100)
    .sort((left, right) => (right.resetAt ?? 0) - (left.resetAt ?? 0))[0];
  return {
    windows,
    limited: {
      until: full?.resetAt ?? now + 3_600_000,
      kind: windowKind(full?.minutes ?? 0),
    },
  };
}
