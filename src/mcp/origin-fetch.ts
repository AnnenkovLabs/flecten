const REDIRECTS = new Set([301, 302, 303, 307, 308]);
const MAX_HOPS = 5;

/**
 * Fetch that never leaves the origin of `url`, so custom headers and tokens reach no other address.
 * A followed redirect keeps the method and body, as 307 and 308 do.
 */
export function originFetch(url: string) {
  const origin = new URL(url).origin;
  return async (input: string | URL, init?: RequestInit): Promise<Response> => {
    let target = new URL(input);
    for (let hop = 0; ; hop += 1) {
      const response = await fetch(target, { ...init, redirect: "manual" });
      const location = response.headers.get("location");
      if (!REDIRECTS.has(response.status) || !location) return response;
      const next = new URL(location, target);
      await response.body?.cancel();
      if (next.origin !== origin || hop === MAX_HOPS)
        throw new Error("MCP redirect to another address refused");
      target = next;
    }
  };
}
