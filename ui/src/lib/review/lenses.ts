import type { ReviewLens } from "../../../../shared/review";

export type CustomLens = Extract<ReviewLens, { kind: "custom" }>;

/** Custom lenses belong to the user, not to one project: they live in the app's storage. */
export const CUSTOM_LENSES_KEY = "flecten.review.customLenses.v1";
export const MAX_CUSTOM_LENSES = 40;

function isCustomLens(value: unknown): value is CustomLens {
  if (!value || typeof value !== "object") return false;
  const lens = value as Record<string, unknown>;
  return (
    lens.kind === "custom" &&
    typeof lens.id === "string" &&
    typeof lens.title === "string" &&
    typeof lens.instructions === "string"
  );
}

export function loadCustomLenses(): CustomLens[] {
  try {
    const parsed: unknown = JSON.parse(localStorage.getItem(CUSTOM_LENSES_KEY) ?? "[]");
    return Array.isArray(parsed) ? parsed.filter(isCustomLens).slice(0, MAX_CUSTOM_LENSES) : [];
  } catch {
    return [];
  }
}

export function saveCustomLenses(lenses: readonly CustomLens[]): void {
  try {
    localStorage.setItem(CUSTOM_LENSES_KEY, JSON.stringify(lenses));
  } catch {
    // Storage can be full or blocked: the lenses then live until the window closes.
  }
}

/** Adds a lens, or gives new instructions to the lens that already has this title. */
export function upsertCustomLens(
  lenses: readonly CustomLens[],
  title: string,
  instructions: string,
): { lenses: CustomLens[]; id: string } | null {
  const name = title.trim().slice(0, 80);
  const text = instructions.trim().slice(0, 4000);
  if (!name || !text) return null;
  const existing = lenses.find((lens) => lens.title.toLowerCase() === name.toLowerCase());
  if (existing) {
    const id = existing.id;
    return {
      lenses: lenses.map((lens) => (lens.id === id ? { ...lens, instructions: text } : lens)),
      id,
    };
  }
  if (lenses.length >= MAX_CUSTOM_LENSES) return null;
  const id = `custom_${crypto.randomUUID().slice(0, 8)}`;
  return { lenses: [...lenses, { kind: "custom", id, title: name, instructions: text }], id };
}
