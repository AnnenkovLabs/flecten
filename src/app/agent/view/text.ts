/** What the window reported, as a nested list with the field names kept. */
export function markdown(data: unknown, depth = 0): string {
  const pad = "  ".repeat(depth);
  return Object.entries(data as Record<string, unknown>)
    .map(([key, value]) => {
      if (Array.isArray(value)) {
        if (value.every((item) => typeof item !== "object"))
          return `${pad}- ${key}: ${value.join(", ") || "none"}`;
        const items = value.map((item) => markdown(item, depth + 1)).join("\n");
        return `${pad}- ${key}:\n${items}`;
      }
      if (value !== null && typeof value === "object")
        return `${pad}- ${key}:\n${markdown(value, depth + 1)}`;
      return `${pad}- ${key}: ${String(value)}`;
    })
    .join("\n");
}
