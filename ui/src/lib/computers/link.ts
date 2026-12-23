/** A pasted pairing link is `https://host/pair#code=…`: the address and the one-time code. */
export function splitLink(text: string): { url: string; code: string; web: boolean } {
  const value = text.trim();
  const parsed = URL.canParse(value) ? new URL(value) : undefined;
  const web = parsed?.protocol === "http:" || parsed?.protocol === "https:";
  const code = (web && new URLSearchParams(parsed?.hash.slice(1)).get("code")) || "";
  return { url: code ? (parsed?.origin ?? value) : value, code, web };
}
