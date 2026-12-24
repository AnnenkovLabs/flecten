// Runs in the page: what a person can read there, as Markdown. Taken from the live page and not
// from its source, so hidden text stays out and web components and spaces between words stay in.
// `element` is the part to read, or null for the page. `site` is the origin whose links are
// written without it; `whole` also reads what stands around the main part.
(element, { site, whole }) => {
  const SKIP = new Set(
    "SCRIPT STYLE NOSCRIPT TEMPLATE HEAD SVG MATH CANVAS SELECT TEXTAREA INPUT IFRAME OBJECT".split(
      " ",
    ),
  );
  const LABEL = 160;
  const ADDRESS = 300;
  const OPENS = new Set(["http:", "https:", "mailto:", "tel:", "file:"]);
  const HEADINGS = ["h1", "h2", "h3", "h4", "h5", "h6"];
  let out = "";
  let space = false;
  let linking = false;
  // Private-use characters are icons of a font.
  const words = (text) => {
    let kept = "";
    for (const char of text) {
      if (!char.trim()) kept += kept.endsWith(" ") ? "" : " ";
      else if ((char < "\ue000" || char > "\uf8ff") && char !== "\u200b") kept += char;
    }
    return kept;
  };
  const put = (text) => {
    const said = words(text);
    if (!said) return;
    if (said === " ") {
      space = true;
      return;
    }
    if ((space || said.startsWith(" ")) && out && !out.endsWith("\n") && !out.endsWith(" "))
      out += " ";
    out += said.trim();
    space = said.endsWith(" ");
  };
  const end = (lines) => {
    space = false;
    if (!out) return;
    while (out.endsWith(" ")) out = out.slice(0, -1);
    let had = 0;
    while (had < lines && out.at(-1 - had) === "\n") had += 1;
    out += "\n".repeat(lines - had);
  };
  /** What `work` writes, on its own and in one line. */
  const apart = (work) => {
    const before = [out, space];
    out = "";
    space = false;
    work();
    const text = words(out).trim();
    [out, space] = before;
    return text;
  };
  const inside = (node) => {
    if (node.shadowRoot) return node.shadowRoot.childNodes;
    const given = node.localName === "slot" ? node.assignedNodes() : [];
    return given.length ? given : node.childNodes;
  };
  const walk = (node, depth) => {
    for (const child of inside(node)) read(child, depth);
  };
  const named = (node) =>
    words(node.getAttribute("aria-label") || node.getAttribute("alt") || "").trim();

  const root = element ?? document.body;
  if (!root) return { text: "", partial: false };
  const said = new Set();
  for (const link of root.querySelectorAll("a[href]"))
    if (link.textContent.trim()) said.add(link.href);

  const address = (link) => {
    const url = link.href;
    if (typeof url !== "string" || url.length > ADDRESS || !OPENS.has(link.protocol)) return "";
    if (url.split("#")[0] === location.href.split("#")[0] && url.includes("#")) return "";
    return site && url.startsWith(`${site}/`) ? url.slice(site.length) : url;
  };
  const link = (node, depth) => {
    linking = true;
    let label = apart(() => walk(node, depth));
    linking = false;
    // A picture that links where words link too says nothing new.
    if (!node.textContent.trim() && said.has(node.href)) return;
    label = label || named(node) || words(node.title).trim();
    if (!label) return;
    const to = address(node);
    put(to ? `[${label.replaceAll("[", "\\[").replaceAll("]", "\\]")}](${to})` : label);
  };
  const table = (node, depth) => {
    const rows = [...node.rows];
    // Tables that only place things on the page are read as text.
    if (
      rows.some((row) =>
        [...row.cells].some((cell) => cell.querySelector("table, h1, h2, h3, form")),
      )
    ) {
      for (const row of rows) for (const cell of row.cells) read(cell, depth);
      return;
    }
    end(2);
    if (node.caption) {
      walk(node.caption, depth);
      end(2);
    }
    rows.forEach((row, index) => {
      if (getComputedStyle(row).display === "none") return;
      const cells = [...row.cells].map((cell) =>
        apart(() => read(cell, depth)).replaceAll("|", "\\|"),
      );
      if (!cells.some(Boolean)) return;
      out += `| ${cells.join(" | ")} |\n`;
      if (
        index === 0 &&
        cells.length > 1 &&
        [...row.cells].every((cell) => cell.localName === "th")
      )
        out += `|${" --- |".repeat(cells.length)}\n`;
    });
    end(2);
  };
  const item = (node, depth) => {
    end(1);
    const list = node.parentElement;
    const number =
      list?.localName === "ol" ? [...list.children].indexOf(node) + (list.start || 1) : 0;
    const mark = `${"  ".repeat(Math.max(0, depth - 1))}${number ? `${number}.` : "-"} `;
    const start = out.length;
    out += mark;
    walk(node, depth);
    // Nothing to read in it, or a heading or block that would end the line after its mark.
    const body = out.slice(start + mark.length).trim();
    out = body
      ? out.slice(0, start) + mark + out.slice(start + mark.length).trimStart()
      : out.slice(0, start);
    end(1);
  };
  const read = (node, depth) => {
    if (node.nodeType === 3) {
      const { visibility } = getComputedStyle(node.parentElement ?? root);
      if (visibility === "visible") put(node.data);
      return;
    }
    if (node.nodeType !== 1 || SKIP.has(node.nodeName.toUpperCase())) return;
    const { display, opacity } = getComputedStyle(node);
    if (display === "none" || opacity === "0") return;
    const tag = node.localName;
    const role = node.getAttribute("role");
    if (!element && (tag === "nav" || role === "navigation" || role === "contentinfo")) return;
    if (!element && tag === "footer" && !node.closest("main, article")) return;
    if (tag === "a" && node.href) return link(node, depth);
    if (tag === "br") return end(1);
    if (tag === "hr") {
      end(2);
      out += "---\n\n";
      return;
    }
    if (tag === "img" || role === "img") {
      const label = named(node);
      if (label && label.length <= LABEL) put(linking ? ` ${label} ` : ` ![${label}]() `);
      return;
    }
    if (tag === "table") return table(node, depth);
    if (tag === "li") return item(node, depth);
    if (tag === "ul" || tag === "ol") {
      end(depth ? 1 : 2);
      walk(node, depth + 1);
      return end(depth ? 1 : 2);
    }
    if (tag === "pre") {
      end(2);
      // biome-ignore lint/performance/useDomNodeTextContent: the lines of a listing are often elements
      out += `\`\`\`\n${node.innerText.trimEnd()}\n\`\`\`\n\n`;
      return;
    }
    if (tag === "code") {
      const text = words(node.textContent).trim();
      if (text) put(`\`${text}\``);
      return;
    }
    const level =
      HEADINGS.indexOf(tag) + 1 || (role === "heading" ? Number(node.ariaLevel) || 2 : 0);
    if (level && !linking) {
      const text = apart(() => walk(node, depth));
      if (!text) return;
      end(2);
      out += `${"#".repeat(level)} ${text}\n\n`;
      return;
    }
    if (display.startsWith("inline") || display === "contents") {
      // Buttons and tags that touch only by their margins.
      if (display !== "inline" && display !== "contents") space = true;
      walk(node, depth);
      if (display !== "inline" && display !== "contents") space = true;
      return;
    }
    const lines =
      tag === "p" || tag === "blockquote" || tag === "article" || tag === "section" ? 2 : 1;
    end(lines);
    if (tag === "blockquote") {
      const text = apart(() => walk(node, depth));
      if (text) out += `> ${text}`;
    } else walk(node, depth);
    end(lines);
  };
  const main =
    element || whole
      ? undefined
      : [...document.querySelectorAll("main, [role=main]")].find(
          (node) => getComputedStyle(node).display !== "none",
        );
  if (main) read(main, 0);
  // A main part with next to nothing in it is not where the page keeps its text.
  const partial = out.trim().length > 500;
  if (!partial) {
    out = "";
    read(root, 0);
  }
  return { text: out.trim(), partial };
};
