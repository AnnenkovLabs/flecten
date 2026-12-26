const NOTE = "\n\nMessage time: ";
const STAMP = "\n\n[time: ";

/** What the user or the tool said, without the time the runtime adds for the model. */
export function untimedText(content: string): string {
  for (const marker of [NOTE, STAMP]) {
    const start = content.lastIndexOf(marker);
    if (start >= 0) return content.slice(0, start);
  }
  return content;
}
