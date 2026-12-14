/** Move within a single visible rail or chooser, never inside another dialog. */
export function moveInList(
  event: KeyboardEvent,
  group: Element | null,
  selector: string,
  axis: "vertical" | "horizontal" | "both" = "vertical",
): HTMLButtonElement | undefined {
  if (
    !group ||
    event.isComposing ||
    event.metaKey ||
    event.ctrlKey ||
    event.altKey ||
    event.shiftKey
  )
    return;
  const forward =
    (axis !== "horizontal" && event.key === "ArrowDown") ||
    (axis !== "vertical" && event.key === "ArrowRight");
  const back =
    (axis !== "horizontal" && event.key === "ArrowUp") ||
    (axis !== "vertical" && event.key === "ArrowLeft");
  if (!forward && !back && event.key !== "Home" && event.key !== "End") return;
  const items = Array.from(group.querySelectorAll<HTMLButtonElement>(selector));
  if (!items.length) return;
  const current =
    event.currentTarget instanceof HTMLButtonElement ? items.indexOf(event.currentTarget) : -1;
  const last = items.length - 1;
  let index: number;
  if (event.key === "Home") index = 0;
  else if (event.key === "End") index = last;
  else if (forward) index = current === last ? 0 : current + 1;
  else index = current <= 0 ? last : current - 1;
  event.preventDefault();
  const next = items[index];
  next?.focus();
  return next;
}

export function radioKeydown(event: KeyboardEvent): void {
  const group = (event.currentTarget as HTMLElement).closest('[role="radiogroup"]');
  moveInList(event, group, 'button[role="radio"]:enabled', "both")?.click();
}

export function tabKeydown(event: KeyboardEvent): void {
  const group = (event.currentTarget as HTMLElement).closest('[role="tablist"]');
  moveInList(event, group, 'button[role="tab"]:enabled', "horizontal")?.click();
}
