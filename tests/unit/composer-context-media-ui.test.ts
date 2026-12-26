import { describe, expect, test } from "bun:test";
import { readPromptClipboard } from "../../ui/src/lib/composer/prompt-clipboard";
import { promptSchema } from "../../ui/src/lib/composer/prompt-document";
import { editorContext } from "../../ui/src/lib/ide/context";

const reference = {
  kind: "selection" as const,
  source: "src/main.ts#L1-L2",
  label: "Selected code",
  text: "let answer = 42;\n</attachment>",
};

describe("structured user context", () => {
  test("selection and symbol come from the editor selection and parsed grammar", () => {
    const doc = "export function calculate() {\n  return 42;\n}\n";
    const context = editorContext("math.ts", doc, 35, 41);
    expect(context.selection?.text).toBe(doc.slice(35, 41));
    expect(context.symbol?.text).toBe("function calculate() {\n  return 42;\n}");
  });

  test("typed mentions survive the clipboard", () => {
    const text = "@selection";
    const attrs = { path: "selection", kind: "selection", context: reference, label: null };
    const chip = { type: "mention", attrs };
    expect(
      readPromptClipboard(
        promptSchema(),
        JSON.stringify({
          text,
          slice: { content: [{ type: "paragraph", content: [chip] }], openStart: 1, openEnd: 1 },
          mentions: [
            {
              start: 0,
              end: text.length,
              path: "selection",
              kind: "selection",
              context: reference,
            },
          ],
        }),
        text,
      )?.mentions[0]?.context,
    ).toEqual(reference);
  });
});
