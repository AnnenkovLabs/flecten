import { expect, test } from "bun:test";
import { suggestionList } from "../../ui/src/lib/composer/suggestion-list";

test("command and context suggestions share keyboard navigation, composition and cleanup", async () => {
  const original = Object.getOwnPropertyDescriptor(globalThis, "Node");
  const target = new EventTarget();
  const ownerDocument = new EventTarget();
  let inPrompt = true;
  Object.defineProperty(globalThis, "Node", { value: EventTarget, configurable: true });
  const prompt = {
    contains: (node: EventTarget) => inPrompt && node === target,
    getAttribute: () => null,
  };
  const parentElement = Object.assign(target, {
    querySelector: () => prompt,
    classList: { contains: () => false },
  });
  const moved: number[] = [];
  const selected: number[] = [];
  let closed = 0;
  const node = {
    ownerDocument,
    parentElement,
    contains: () => false,
    isConnected: false,
  } as unknown as Parameters<typeof suggestionList>[0];
  const options = {
    count: 3,
    active: 0,
    onMove: (index: number) => moved.push(index),
    onSelect: (index: number) => selected.push(index),
    onClose: () => {
      closed += 1;
    },
  };
  const action = suggestionList(node, options);
  function press(key: string, extra = {}) {
    const event = new Event("keydown", { cancelable: true });
    Object.assign(
      event,
      { key, isComposing: false, altKey: false, ctrlKey: false, metaKey: false },
      extra,
    );
    target.dispatchEvent(event);
    return event.defaultPrevented;
  }
  try {
    expect(press("ArrowDown")).toBe(true);
    expect(moved).toEqual([1]);
    action.update({ ...options, active: 2 });
    press("ArrowDown");
    press("ArrowUp");
    expect(moved).toEqual([1, 2, 1]);
    expect(press("Enter")).toBe(true);
    expect(selected).toEqual([2]);
    expect(press("Enter", { isComposing: true })).toBe(false);
    expect(press("ArrowDown", { ctrlKey: true })).toBe(false);
    expect(press("x")).toBe(false);
    inPrompt = false;
    expect(press("Enter")).toBe(false);
    expect(selected).toEqual([2]);
    inPrompt = true;
    action.update({ ...options, count: 0 });
    expect(press("Enter")).toBe(false);
    press("ArrowDown");
    expect(moved).toHaveLength(3);
    press("Escape");
    expect(closed).toBe(1);
    ownerDocument.dispatchEvent(new Event("pointerdown"));
    expect(closed).toBe(2);
    action.destroy();
    expect(press("Escape")).toBe(false);
    ownerDocument.dispatchEvent(new Event("pointerdown"));
    expect(closed).toBe(2);
  } finally {
    action.destroy();
    if (original) Object.defineProperty(globalThis, "Node", original);
    else Reflect.deleteProperty(globalThis, "Node");
  }
});
