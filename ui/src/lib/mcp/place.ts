import { tick } from "svelte";

/** Where the person was before going one view deeper. */
export interface Place {
  key: string | undefined;
  scroll: number;
}

export function place(): Place {
  const active = document.activeElement as HTMLElement | null;
  return {
    key: active?.closest<HTMLElement>("[data-mcp-key]")?.dataset.mcpKey,
    scroll: document.querySelector(".main-scroll")?.scrollTop ?? 0,
  };
}

export function restore(saved: Place): void {
  void tick().then(() => {
    const box = document.querySelector<HTMLElement>(".main-scroll");
    if (box) box.scrollTop = saved.scroll;
    if (saved.key)
      document
        .querySelector<HTMLElement>(`[data-mcp-key="${CSS.escape(saved.key)}"]`)
        ?.focus({ preventScroll: true });
  });
}
