/** Native buttons own activation. Arrow keys move the single Tab stop and selection together. */
export function navigateChoice(event: KeyboardEvent): void {
  const button = event.currentTarget;
  if (!(button instanceof HTMLButtonElement) || !button.parentElement) return;
  if (event.altKey || event.ctrlKey || event.metaKey || event.isComposing) return;
  const radio = button.getAttribute("role") === "radio";
  const previous = event.key === "ArrowLeft" || (radio && event.key === "ArrowUp");
  const next = event.key === "ArrowRight" || (radio && event.key === "ArrowDown");
  if (!previous && !next && event.key !== "Home" && event.key !== "End") return;
  const choices = [
    ...button.parentElement.querySelectorAll<HTMLButtonElement>(":scope > button:enabled"),
  ];
  const current = choices.indexOf(button);
  if (current === -1) return;
  event.preventDefault();
  const step = (current + (previous ? -1 : 1) + choices.length) % choices.length;
  const target =
    event.key === "Home" ? choices[0] : event.key === "End" ? choices.at(-1) : choices[step];
  if (target && target !== button) {
    target.focus();
    target.click();
  }
}
