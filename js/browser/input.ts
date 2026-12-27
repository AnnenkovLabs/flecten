import type { ElementHandle, Frame, Page } from "playwright-core";
import type { BrowserInput } from "../../shared/browser";
import { pageFunction } from "./devtools/format";

/** The person's mouse and keyboard on a page. */

const FOCUSED = pageFunction(`() => {
  let element = document.activeElement;
  while (element?.shadowRoot?.activeElement) element = element.shadowRoot.activeElement;
  return element;
}`);

/** A password field gives nothing, as in any browser. */
const SELECTED = pageFunction(`() => {
  let element = document.activeElement;
  while (element?.shadowRoot?.activeElement) element = element.shadowRoot.activeElement;
  if (element?.type === "password") return "";
  if (typeof element?.selectionStart === "number")
    return element.value.slice(element.selectionStart, element.selectionEnd);
  return String(getSelection());
}`);

/** The selected text of the document that has the keyboard, which may be a frame. */
async function selection(page: Page): Promise<string> {
  let frame: Frame = page.mainFrame();
  for (;;) {
    const focused = await frame.evaluateHandle(FOCUSED);
    const inner = await (focused.asElement() as ElementHandle | null)?.contentFrame();
    if (!inner) return String(await frame.evaluate(SELECTED));
    frame = inner;
  }
}

/** `copy` and `cut` give the text, because the clipboard of this browser is not the computer's. */
export async function sendInput(page: Page, input: BrowserInput): Promise<string | undefined> {
  const { mouse, keyboard } = page;
  switch (input.kind) {
    case "move":
      await mouse.move(input.x, input.y);
      return;
    case "down":
    case "up": {
      await mouse.move(input.x, input.y);
      const options = { button: input.button, clickCount: input.clicks };
      await (input.kind === "down" ? mouse.down(options) : mouse.up(options));
      return;
    }
    case "wheel":
      await mouse.move(input.x, input.y);
      await mouse.wheel(input.dx, input.dy);
      return;
    case "key":
      await keyboard.press(input.key);
      return;
    case "text":
      await keyboard.insertText(input.text);
      return;
    case "copy":
    case "cut": {
      const text = await selection(page);
      // The page still sees the shortcut, so that it cuts and runs its own handlers.
      await keyboard.press(input.kind === "cut" ? "ControlOrMeta+x" : "ControlOrMeta+c");
      return text;
    }
  }
}
