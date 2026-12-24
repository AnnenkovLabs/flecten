import type { BrowserInput } from "../../../../shared/browser";

export interface Size {
  width: number;
  height: number;
}

/** The largest size of the page inside the stage; the runtime gives the page the pane's shape. */
export function fitPage(stage: Size, page: Size): Size {
  const scale = Math.max(0, Math.min(stage.width / page.width, stage.height / page.height));
  return { width: page.width * scale, height: page.height * scale };
}

/** A pointer position over the drawn page, in the CSS pixels of the page. */
export function pagePoint(
  event: { clientX: number; clientY: number },
  drawn: { left: number; top: number; width: number; height: number },
  page: Size,
): { x: number; y: number } {
  const at = (offset: number, shown: number, real: number) =>
    shown > 0 ? Math.round(Math.max(0, Math.min(real, (offset / shown) * real))) : 0;
  return {
    x: at(event.clientX - drawn.left, drawn.width, page.width),
    y: at(event.clientY - drawn.top, drawn.height, page.height),
  };
}

type Key = Pick<
  KeyboardEvent,
  "key" | "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey" | "getModifierState"
>;

const MODIFIERS = new Set(["Control", "Shift", "Alt", "Meta", "AltGraph", "CapsLock"]);

/** What a key press sends to the page; null for presses that mean nothing alone. */
export function keyInput(event: Key): BrowserInput | null {
  const { key } = event;
  if (MODIFIERS.has(key) || key === "Dead" || key === "Process" || key === "Unidentified")
    return null;
  const printable = [...key].length === 1;
  const altGraph = event.getModifierState("AltGraph");
  const command = !altGraph && (event.ctrlKey || event.metaKey || event.altKey);
  if (printable && !command) {
    // Playwright presses only the keys of a US keyboard; other letters arrive as text.
    return key >= " " && key <= "~" ? { kind: "key", key } : { kind: "text", text: key };
  }
  // With another keyboard layout the shortcut is the physical key, not the letter it types.
  const name =
    printable && event.code.startsWith("Key")
      ? event.code.slice(3).toLowerCase()
      : printable && event.code.startsWith("Digit")
        ? event.code.slice(5)
        : key;
  const held = [
    event.ctrlKey && "Control",
    event.metaKey && "Meta",
    event.altKey && "Alt",
    event.shiftKey && "Shift",
  ].filter(Boolean);
  return { kind: "key", key: [...held, name].join("+") };
}
