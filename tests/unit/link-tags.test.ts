import { beforeEach, describe, expect, test } from "bun:test";
import { getSchema } from "@tiptap/core";
import { undo } from "@tiptap/pm/history";
import { Node } from "@tiptap/pm/model";
import { EditorState, type Transaction } from "@tiptap/pm/state";
import { promptContent, promptSnapshot } from "../../ui/src/lib/composer/prompt-document";
import { promptEditing } from "../../ui/src/lib/composer/prompt-keys";
import { PASTED } from "../../ui/src/lib/composer/prompt-links";
import { promptExtensions } from "../../ui/src/lib/composer/prompt-schema";
import { setLocale } from "../../ui/src/lib/i18n.svelte";
import { linkMarkCss } from "../../ui/src/lib/link-tags/marks";
import { linkReferences } from "../../ui/src/lib/link-tags/references";
import { linkTag, splitLinks } from "../../ui/src/lib/link-tags/tag";
import { renderMarkdown } from "../../ui/src/lib/markdown/render";

const GH = "https://github.com/acme/harbor";
const shown = (href: string) => {
  const tag = linkTag(href);
  return tag && `${tag.mark}: ${tag.label}`;
};

/** The short references found in a text, as `label > path on the site`. */
const referencesIn = (text: string) =>
  linkReferences([{ type: "text", raw: text, text }], "github.com", "acme/harbor").flatMap(
    (token) =>
      token.type === "link"
        ? [`${token.text} > ${token.href.slice("https://github.com/".length)}`]
        : [],
  );

describe("GitHub short references", () => {
  const sha = "abcdef1234567890abcdef1234567890abcdef12";
  test.each<[string, string[]]>([
    ["#12", ["#12 > acme/harbor/issues/12"]],
    ["(#12), #3.", ["#12 > acme/harbor/issues/12", "#3 > acme/harbor/issues/3"]],
    ["o.x/r_y#3", ["o.x/r_y#3 > o.x/r_y/issues/3"]],
    ["fork#4", ["fork#4 > fork/harbor/issues/4"]],
    ["GH-7 gh-8", ["GH-7 > acme/harbor/issues/7", "gh-8 > acme/harbor/issues/8"]],
    ["GH-5#3", ["GH-5#3 > GH-5/harbor/issues/3"]],
    ["é#1", ["#1 > acme/harbor/issues/1"]],
    ["ſ#1", ["ſ#1 > ſ/harbor/issues/1"]],
    ["#0 #012 #12a #12_ GH-0 GH-1a ##", []],
    ["./#1 a\\#1 a-#1x a.b#1 a/b/c#1 xGH-1 .deadbeef", []],
    ["-#1", ["-#1 > -/harbor/issues/1"]],
    ["deadbeef1", ["deadbee > acme/harbor/commit/deadbeef1"]],
    [sha, [`abcdef1 > acme/harbor/commit/${sha}`]],
    ["o/r@DEADBEEF", ["o/r@DEADBEE > o/r/commit/DEADBEEF"]],
    ["fork@deadbeef", ["fork@deadbee > fork/harbor/commit/deadbeef"]],
    [`${sha}3 abcdef 1234567 deadbeef- deadbeef/ deadbeef@ deadbeefg`, []],
    ["#deadbeef a/b#deadbeef abcdef1..abcdef2 deadbeef...x", []],
    [
      "deadbeef. deadbeef....x",
      ["deadbee > acme/harbor/commit/deadbeef", "deadbee > acme/harbor/commit/deadbeef"],
    ],
    ["@ada, @abcdef12.", ["@ada > ada", "@abcdef12 > abcdef12"]],
    ["@acme/core-team", ["@acme/core-team > orgs/acme/teams/core-team"]],
    ["@ada- @a-b_c @a/b-c_", ["@ada > ada", "@a > a", "@a/b > orgs/a/teams/b"]],
    ["@pytest.mark @angular/* @ada_x @-ada a@b.com x@ada", []],
  ])("%s", (text, expected) => expect(referencesIn(text)).toEqual(expected));
});

describe("link tags", () => {
  beforeEach(() => setLocale("en"));

  test.each([
    [GH, "github: acme/harbor"],
    ["https://github.com/acme", "github: acme"],
    [`${GH}/pull/22`, "github: PR #22"],
    [`${GH}/pull/22/files#diff-1`, "github: PR #22 · changes"],
    [`${GH}/pull/22#discussion_r5`, "github: PR #22 · comment"],
    [`${GH}/pull/22#pullrequestreview-5`, "github: PR #22 · review"],
    [`${GH}/pull/22/commits/a1b2c3d4e5f6`, "github: PR #22 · a1b2c3d"],
    [`${GH}/pull/new`, "github: acme/harbor · pull/new"],
    [`${GH}/issues/7#issuecomment-1`, "github: Issue #7 · comment"],
    [`${GH}/discussions/3`, "github: Discussion #3"],
    [`${GH}/commit/a1b2c3d4e5f6`, "github: a1b2c3d"],
    [`${GH}/compare/main...tides`, "github: main...tides"],
    [`${GH}/blob/main/src/berths.ts#L10-L20`, "github: berths.ts:10-20"],
    [`${GH}/tree/feature/tides`, "github: harbor · feature/tides"],
    [`${GH}/actions/runs/1/job/2`, "github: Job 2"],
    [`${GH}/actions/runs/18234`, "github: Run 18234"],
    [`${GH}/actions/workflows/ci.yml`, "github: ci.yml"],
    [`${GH}/releases/tag/v1.2.0`, "github: harbor · v1.2.0"],
    [`${GH}/pulls`, "github: acme/harbor · PR"],
    ["https://raw.githubusercontent.com/acme/harbor/main/README.md", "github: README.md"],
    ["https://gitlab.com/a/b/harbor/-/merge_requests/5#note_1", "gitlab: MR !5 · comment"],
    ["https://linear.app/acme/issue/ENG-12/tides", "linear: ENG-12"],
    ["https://acme.atlassian.net/browse/HARB-9", "ticket: HARB-9"],
    ["https://www.npmjs.com/package/@tiptap/core/v/3.0.0", "npm: @tiptap/core@3.0.0"],
    ["https://pypi.org/project/httpx/", "python: httpx"],
    ["https://stackoverflow.com/questions/1/how-to-dock", "question: How to dock"],
    ["https://youtu.be/abc?t=95", "youtube: YouTube · 1:35"],
    ["https://www.figma.com/design/x1/Harbor-app?node-id=1", "figma: Harbor app"],
    ["https://uk.wikipedia.org/wiki/%D0%9F%D0%BE%D1%80%D1%82", "wikipedia: Порт"],
    ["https://x.com/acme/status/1", "x: @acme · post"],
    ["http://localhost:5173/arrivals", "local: localhost:5173/arrivals"],
    ["https://example.com/docs/guide/start", "web: example.com/…/start"],
    ["mailto:dock@example.com", "mail: dock@example.com"],
  ])("%s", (href, expected) => expect(shown(href)).toBe(expected));

  test("a look-alike address shows its own host and no borrowed logo", () => {
    expect(shown("https://github.com@evil.test/acme/harbor/pull/2")).toBe("web: evil.test/…/2");
    expect(shown("https://github.com.evil.test/a")).toBe("web: github.com.evil.test/a");
    expect(shown("https://github.com:8443/a/b")).toBe("web: github.com:8443/…/b");
    expect(shown("https://constructor/a")).toBe("web: constructor/a");
    expect(linkTag("javascript:alert(1)")).toBeNull();
  });

  test("addresses in a sentence leave its punctuation outside", () => {
    const text = `See (${GH}/pull/2), https://en.wikipedia.org/wiki/Port_(city). xhttps://no.test https:// end`;
    const parts = splitLinks(text);
    expect(parts.flatMap((part) => part.href ?? [])).toEqual([
      `${GH}/pull/2`,
      "https://en.wikipedia.org/wiki/Port_(city)",
    ]);
    expect(parts.map((part) => part.href ?? part.text).join("")).toBe(text);
  });

  test("Markdown shows a bare address as a tag and keeps the words of a named link", () => {
    const bare = renderMarkdown(`${GH}/pull/2?a=1&b=2`);
    expect(bare).toContain('class="link-tag link-mark link-mark-github"');
    expect(bare).toContain(">PR #2</a>");
    const named = renderMarkdown(`[the fix](${GH}/pull/2) and [docs](https://example.com)`);
    expect(named).toContain('class="link-mark link-mark-github"');
    expect(named).toContain(">the fix</a>");
    expect(named).toContain('<a href="https://example.com" class="link-mark link-mark-web"');
    expect(renderMarkdown("`https://example.com`")).not.toContain("link-tag");
    const [outline = "", filled = ""] = linkMarkCss().split(':root[data-tag-icons="filled"]{');
    expect(outline).toContain(".link-mark-github{");
    // The black GitHub logo keeps the colour of the text; the others get their own colours.
    expect(filled).not.toContain(".link-mark-github{");
    expect(filled).toContain(`.link-mark-slack{--link-mark:url("data:image/svg+xml,`);
    expect(filled).not.toContain("undefined");
  });

  test("the composer tags a finished address and sends it unchanged", () => {
    const schema = getSchema(promptExtensions);
    const plugins = promptEditing.config.addProseMirrorPlugins?.call({} as never) ?? [];
    let state = EditorState.create({ schema, plugins });
    const dispatch = (tr: Transaction) => {
      state = state.apply(tr);
    };
    const tags = () => {
      const found: string[] = [];
      state.doc.descendants((node) => {
        if (node.type.name === "address") found.push(node.attrs.href);
      });
      return found;
    };
    const url = `${GH}/pull/22`;
    for (const char of url) dispatch(state.tr.insertText(char));
    expect(tags()).toEqual([]);
    dispatch(state.tr.insertText(" "));
    expect(tags()).toEqual([url]);
    expect(promptSnapshot(state.doc)).toEqual({ text: `${url} `, mentions: [] });
    undo(state, dispatch);
    expect(tags()).toEqual([]);

    state = EditorState.create({ schema, plugins });
    dispatch(state.tr.insertText(url).setMeta(PASTED, true));
    expect(tags()).toEqual([url]);
    dispatch(state.tr.insertText("now"));
    expect(promptSnapshot(state.doc).text).toBe(`${url} now`);

    const draft = Node.fromJSON(schema, promptContent(`Fix ${url}\nplease`));
    expect(draft.firstChild?.child(1).type.name).toBe("address");
    expect(promptSnapshot(draft).text).toBe(`Fix ${url}\nplease`);
  });
});
