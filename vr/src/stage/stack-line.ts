export function stackLine(stack: string): { line: number; column: number } | undefined {
  const marker = "scene.js:";
  let offset = stack.indexOf(marker);
  while (offset !== -1) {
    const start = offset + marker.length;
    let end = start;
    while (stack.charAt(end) >= "0" && stack.charAt(end) <= "9") end++;
    if (end > start) {
      const line = Number.parseInt(stack.slice(start, end), 10);
      const column = stack[end] === ":" ? Number.parseInt(stack.slice(end + 1), 10) || 0 : 0;
      return { line, column };
    }
    offset = stack.indexOf(marker, start);
  }
  return undefined;
}
