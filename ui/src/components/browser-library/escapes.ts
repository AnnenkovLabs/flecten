/** Escape leaves the form it is pressed in, and the settings around it stay open. */
export function escapes(node: HTMLElement, leave: () => void): { destroy(): void } {
  const keydown = (event: KeyboardEvent): void => {
    if (event.key !== "Escape" || event.defaultPrevented) return;
    event.preventDefault();
    event.stopPropagation();
    leave();
  };
  node.addEventListener("keydown", keydown);
  return { destroy: () => node.removeEventListener("keydown", keydown) };
}
