/** Hosts as the vault names sites: lower case, without a leading dot or `www.`. */

export function hostOf(domain: string): string {
  let host = domain.toLowerCase();
  if (host.startsWith(".")) host = host.slice(1);
  return host.startsWith("www.") ? host.slice(4) : host;
}

export function hostOfUrl(url: string): string | undefined {
  try {
    const parsed = new URL(url);
    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return undefined;
    return hostOf(parsed.hostname) || undefined;
  } catch {
    return undefined;
  }
}

export const isUnderAny = (host: string, sites: readonly string[]): boolean =>
  sites.some((site) => host === site || host.endsWith(`.${site}`));
