/** How far away the pointer still gets noticed, in CSS pixels. */
export const NOTICE = 260;

/** Where a mascot with this box should look to follow the pointer, -1..1 each way (up is positive), or null when it is far away. */
export function gazeAt(
  box: { left: number; top: number; width: number; height: number },
  pointer: { x: number; y: number } | null,
): { x: number; y: number } | null {
  if (!pointer) return null;
  const dx = pointer.x - (box.left + box.width / 2);
  const dy = pointer.y - (box.top + box.height / 2);
  if (Math.hypot(dx, dy) > NOTICE) return null;
  const reach = Math.max(box.width, 40);
  return { x: Math.max(-1, Math.min(1, dx / reach)), y: Math.max(-1, Math.min(1, -dy / reach)) };
}
