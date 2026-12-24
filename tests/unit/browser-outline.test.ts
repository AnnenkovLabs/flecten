import { describe, expect, test } from "bun:test";
import { outlineChanges, outlineLines, renderOutline } from "../../src/browser/outline";

// Recorded from `page.ariaSnapshot({ mode: "ai" })` of Playwright 1.60 in Chrome.
const SNAPSHOT = `- generic [active] [ref=e1]:
  - banner [ref=e2]:
    - navigation "Main" [ref=e3]:
      - link "Home" [ref=e4] [cursor=pointer]:
        - /url: /a
      - 'link "Docs: intro \\"x\\"" [ref=e5] [cursor=pointer]':
        - /url: /b
  - main [ref=e6]:
    - heading "Title" [level=1] [ref=e7]
    - paragraph [ref=e10]: "Some bold text with a colon: here."
    - form "Sign in" [ref=e11]:
      - textbox "Email" [ref=e13]: a@b.c
      - textbox "Password" [ref=e15]: hunter2
      - button "Go" [disabled] [ref=e19]
    - iframe [ref=e25]:
      - generic [active] [ref=f1e1]:
        - button "Inner" [ref=f1e2]`;

const text = (secrets?: Set<string>, typed?: Set<string>) =>
  renderOutline(outlineLines(SNAPSHOT, secrets, typed));

describe("browser outline", () => {
  test("drops addresses, cursor marks and empty wrappers", () => {
    const shown = text();
    expect(shown).not.toContain("/url");
    expect(shown).not.toContain("cursor");
    expect(shown).not.toContain("generic");
    expect(shown).toContain('- link "Docs: intro \\"x\\"" [ref=e5]');
    expect(shown).toContain('- button "Inner" [ref=f1e2]');
  });

  test("never shows a password, and hides typed values only in fields", () => {
    expect(text(new Set(["hunter2"]))).toContain('"Password" [ref=e15]: (hidden)');
    const typed = text(new Set(), new Set(["a@b.c", "Some bold text with a colon: here."]));
    expect(typed).toContain('"Email" [ref=e13]: (hidden)');
    expect(typed).toContain("paragraph [ref=e10]: Some bold text");
  });

  test("finds, narrows to a ref and keeps controls under the cap", () => {
    const lines = outlineLines(SNAPSHOT);
    expect(renderOutline(lines, { find: "inner" })).toContain("main [ref=e6]");
    expect(renderOutline(lines, { ref: "e3" })).not.toContain("main");
    expect(renderOutline(lines, { ref: "e99" })).toContain("no e99");
    const long = `${SNAPSHOT}\n- paragraph [ref=e40]: ${"word ".repeat(2000)}`;
    const capped = renderOutline(outlineLines(long));
    expect(capped).toContain('button "Inner"');
    expect(capped).toContain("1 lines left out at each ...");
  });

  test("reports only what changed", () => {
    const before = outlineLines(SNAPSHOT);
    expect(outlineChanges(before, outlineLines(SNAPSHOT))).toBe("");
    const after = outlineLines(SNAPSHOT.replace('button "Go" [disabled] [ref=e19]', "text: Sent"));
    const changes = outlineChanges(before, after);
    expect(changes).toContain('form "Sign in"');
    expect(changes).toContain("text: Sent");
    expect(changes).toContain("Elements that are no longer there: 1");
    expect(changes).not.toContain("Email");
  });
});
