import type { StoredCookie } from "../types";

/** Latest expiry playwright accepts. */
const MAX_EXPIRES = 253_402_300_799;

export function expired(cookie: { expires: number }): boolean {
  return cookie.expires !== -1 && cookie.expires <= Date.now() / 1000;
}

export function sameSiteOf(value: unknown): StoredCookie["sameSite"] {
  return value === 0 ? "None" : value === 2 ? "Strict" : "Lax";
}

/**
 * One cookie a browser refuses fails the whole new context, so what another browser stored is
 * brought inside the rules: oversized entries are dropped, insecure `None` becomes `Lax`.
 */
export function usableCookie(cookie: StoredCookie): StoredCookie | undefined {
  const tooLarge = cookie.name.length + cookie.value.length > 4096;
  if (tooLarge || !cookie.domain || !cookie.path.startsWith("/")) return undefined;
  return {
    ...cookie,
    expires: cookie.expires === -1 ? -1 : Math.min(cookie.expires, MAX_EXPIRES),
    sameSite: cookie.sameSite === "None" && !cookie.secure ? "Lax" : cookie.sameSite,
  };
}
