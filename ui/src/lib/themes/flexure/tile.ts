/** Every project keeps one hue, taken from its name. */
export function tileHue(name: string): number {
  let sum = 0;
  for (const char of name) sum = (sum * 31 + (char.codePointAt(0) ?? 0)) % 3600;
  // Golden angle steps keep neighbouring sums far apart on the wheel.
  return Math.round((sum * 137.508) % 360);
}
