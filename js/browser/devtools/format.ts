/** Small text helpers shared by the DevTools reports. */

export function clip(text: string, max: number): string {
  return text.length <= max ? text : `${text.slice(0, max)}... (${text.length - max} more chars)`;
}

export function oneLine(text: string, max: number): string {
  return clip(text.replaceAll("\r", "").replaceAll("\n", " "), max);
}

export function bytes(value: number): string {
  if (value < 1_000) return `${value}B`;
  if (value < 1_000_000) return `${(value / 1_000).toFixed(1)}kB`;
  return `${(value / 1_000_000).toFixed(1)}MB`;
}

export function ms(value: number): string {
  return value < 1_000 ? `${Math.round(value)}ms` : `${(value / 1_000).toFixed(2)}s`;
}

export function plural(count: number, word: string): string {
  return `${count} ${word}${count === 1 ? "" : "s"}`;
}

/** Last path part of an address, for `file:line` references. */
export function fileName(url: string): string {
  if (url.startsWith("data:")) return "(inline)";
  const path = url.split("?")[0] ?? url;
  return path.slice(path.lastIndexOf("/") + 1) || path;
}

/** An in-page script file turned into a call with one JSON argument. */
export function pageCall(script: string, argument: unknown): string {
  const body = script.trim();
  return `(${body.endsWith(";") ? body.slice(0, -1) : body})(${JSON.stringify(argument)})`;
}

/**
 * In-page source as a function Playwright can call with arguments: it only evaluates a string,
 * and it reads a function through `toString`. Nothing of the source runs in this process.
 */
export function pageFunction(source: string): (argument: unknown) => unknown {
  return Object.assign((argument: unknown) => argument, { toString: () => source });
}

/** A fenced code block that its contents cannot close. */
export function markdownCode(text: string, language = "text"): string {
  let longest = 0;
  let run = 0;
  for (const character of text) {
    run = character === "`" ? run + 1 : 0;
    longest = Math.max(longest, run);
  }
  const fence = "`".repeat(Math.max(3, longest + 1));
  return `${fence}${language}\n${text}\n${fence}`;
}
