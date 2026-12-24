/** What Enter in the address field opens: an address as typed, or a search for anything else. */
export function addressTarget(input: string): string {
  const text = input.trim();
  if (!text) return "";
  if (!text.includes(" ")) {
    if (text.includes("://") || text.startsWith("about:") || text.startsWith("data:")) return text;
    const url = URL.canParse(`https://${text}`) ? new URL(`https://${text}`) : undefined;
    const host = url?.hostname ?? "";
    // The local computer rarely has a certificate.
    if (host === "localhost" || host === "[::1]" || host.startsWith("127."))
      return `http://${text}`;
    const labels = host.split(".");
    if (labels.length > 1 && labels.every(Boolean)) return `https://${text}`;
  }
  return `https://duckduckgo.com/?q=${encodeURIComponent(text)}`;
}
