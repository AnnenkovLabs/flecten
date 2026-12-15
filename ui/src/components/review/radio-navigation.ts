/** Keep both segmented and timeline choices in their displayed order. */
export function navigateRadio(event: KeyboardEvent): void {
  if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey) return;
  const current = event.currentTarget;
  if (!(current instanceof HTMLButtonElement)) return;
  const group = current.closest('[role="radiogroup"]');
  if (!group) return;
  const options = [...group.querySelectorAll<HTMLButtonElement>('button[role="radio"]:enabled')];
  const index = options.indexOf(current);
  if (index < 0) return;
  let target: HTMLButtonElement | undefined;
  if (event.key === "Home") target = options[0];
  else if (event.key === "End") target = options.at(-1);
  else if (event.key === "ArrowRight" || event.key === "ArrowDown")
    target = options[index + 1] ?? options[0];
  else if (event.key === "ArrowLeft" || event.key === "ArrowUp")
    target = options[index - 1] ?? options.at(-1);
  else return;
  event.preventDefault();
  target?.focus();
  if (target?.getAttribute("aria-checked") !== "true") target?.click();
}
