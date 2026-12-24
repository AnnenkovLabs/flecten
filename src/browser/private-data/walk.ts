/** Applies `change` to every string inside plain data. Keys and picture bytes stay as they are. */
export function mapStrings<T>(value: T, change: (text: string) => string): T {
  const walk = (entry: unknown): unknown => {
    if (typeof entry === "string") return change(entry);
    if (Array.isArray(entry)) return entry.map(walk);
    if (entry === null || typeof entry !== "object" || ArrayBuffer.isView(entry)) return entry;
    const picture = "mediaType" in entry || "mimeType" in entry;
    return Object.fromEntries(
      Object.entries(entry).map(([key, inner]) => [
        key,
        picture && key === "data" ? inner : walk(inner),
      ]),
    );
  };
  return walk(value) as T;
}
