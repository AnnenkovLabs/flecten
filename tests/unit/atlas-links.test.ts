import { describe, expect, test } from "bun:test";
import { splitPage } from "../../ui/src/lib/atlas/frontmatter";
import { type PageLink, resolvePage, wikiLabel } from "../../ui/src/lib/atlas/links";

const page = (path: string, title: string) =>
  ({ path, title, kind: "page", space: "project" }) as PageLink;

describe("wiki links", () => {
  const pages = [page("auth.md", "Auth"), page("c.md", "C#"), page("old/auth.md", "Auth")];

  test("a label or a section still names the page, and a title may hold the mark", () => {
    for (const inside of ["auth", "AUTH|sign in", "Auth#Keys", "auth.md#Keys|keys"])
      expect(resolvePage(pages, inside)?.path).toBe("auth.md");
    expect(resolvePage(pages, "c#")?.path).toBe("c.md");
    expect(resolvePage(pages, "gone|label")).toBeUndefined();
  });

  test("the label is shown, else the title", () => {
    expect(wikiLabel("auth|sign in", pages[0])).toBe("sign in");
    expect(wikiLabel("auth#Keys", pages[0])).toBe("Auth");
    expect(wikiLabel("gone", undefined)).toBe("gone");
  });
});

describe("a page with a byte order mark", () => {
  test("has its header", () => {
    expect(splitPage("\uFEFF---\ntitle: A\n---\nText").body).toBe("Text");
  });
});
