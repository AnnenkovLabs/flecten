import { describe, expect, test } from "bun:test";
import { renderMarkdown } from "../../ui/src/lib/markdown/render";

describe("v0.2.5 unified bash, hidden done, contour-aware tools, prompts, and Markdown nav links", () => {
  test("renderMarkdown turns backtick, bare, and markdown flecten:// menu links into clickable links while rejecting unsafe flecten URLs", () => {
    const fromBackticks = renderMarkdown(
      "Выбери модель (`flecten://settings/providers` и `flecten://settings/models`)",
    );
    expect(fromBackticks).toContain('href="flecten://settings/providers"');
    expect(fromBackticks).toContain('href="flecten://settings/models"');
    expect(fromBackticks).toContain('class="flecten-nav-link ');
    expect(fromBackticks).not.toContain('target="_blank"');

    const fromBareAndMd = renderMarkdown(
      "Открой flecten://panel/changes или [Выбор модели](flecten://models). Блок: `flecten://run?command=rm`",
    );
    expect(fromBareAndMd).toContain('href="flecten://panel/changes"');
    expect(fromBareAndMd).toContain('href="flecten://models"');
    expect(fromBareAndMd).not.toContain('href="flecten://run?command=rm"');
  });
});
