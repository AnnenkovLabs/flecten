import type { CDPSession, ElementHandle, Page } from "playwright-core";
import { clip, fileName, pageFunction } from "./format";
import { originalPosition, SourceMaps } from "./sourcemap";

export const PSEUDO_STATES = ["hover", "focus", "active", "focus-visible"] as const;
export type PseudoState = (typeof PSEUDO_STATES)[number];

const ALWAYS = ["display", "color", "background-color", "font-size"];
const INHERITED = new Set([
  "color",
  "cursor",
  "direction",
  "font",
  "font-family",
  "font-size",
  "font-style",
  "font-weight",
  "letter-spacing",
  "line-height",
  "text-align",
  "text-transform",
  "visibility",
  "white-space",
  "word-spacing",
]);
const SHOWN = 30;

// The parts of the protocol's CSS types that are read; playwright-core does not export them.
interface Property {
  name: string;
  value: string;
  important?: boolean;
  disabled?: boolean;
  parsedOk?: boolean;
  range?: object;
  longhandProperties?: Property[];
}
interface Position {
  startLine: number;
  startColumn: number;
}
interface Style {
  styleSheetId?: string;
  range?: Position;
  cssProperties: Property[];
}
interface Match {
  rule: {
    origin: string;
    selectorList: { text: string; selectors: { text: string; range?: Position }[] };
    style: Style;
  };
  matchingSelectors: number[];
}
interface Box {
  width: number;
  height: number;
  content: number[];
  padding: number[];
  border: number[];
  margin: number[];
}
interface Sheet {
  styleSheetId: string;
  sourceURL: string;
  sourceMapURL?: string;
  startLine: number;
  isInline: boolean;
}

type Sheets = Map<string, Sheet>;
const sheetsOf = new WeakMap<CDPSession, Sheets>();

async function stylesheets(cdp: CDPSession): Promise<Sheets> {
  let sheets = sheetsOf.get(cdp);
  if (!sheets) {
    const fresh: Sheets = new Map();
    cdp.on("CSS.styleSheetAdded", ({ header }) => fresh.set(header.styleSheetId, header));
    sheets = fresh;
    sheetsOf.set(cdp, sheets);
  }
  await cdp.send("DOM.enable");
  await cdp.send("CSS.enable");
  return sheets;
}

/** Protocol node of an element of the page or of a same-origin frame. */
async function nodeId(cdp: CDPSession, handle: ElementHandle): Promise<number> {
  await handle.evaluate(pageFunction("element => { window.top.__flectenNode = element }"));
  const { result } = await cdp.send("Runtime.evaluate", {
    expression:
      "(() => { const node = window.__flectenNode; delete window.__flectenNode; return node })()",
  });
  if (!result.objectId)
    throw new Error("The element is in a frame of another site; its CSS is not readable.");
  await cdp.send("DOM.getDocument", { depth: 0 });
  const { nodeId } = await cdp.send("DOM.requestNode", { objectId: result.objectId });
  await cdp.send("Runtime.releaseObject", { objectId: result.objectId });
  return nodeId;
}

const DESCRIBE = `element => {
  const name = (node) => node.tagName.toLowerCase() + (node.id ? "#" + node.id : "") +
    [...node.classList].slice(0, 3).map((part) => "." + part).join("");
  let hidden = "";
  for (let node = element; node; node = node.parentElement)
    if (getComputedStyle(node).display === "none") hidden = name(node);
  return { name: name(element), hidden };
}`;

interface Declaration {
  userAgent: boolean;
  value: string;
  important: boolean;
  from: string;
}

interface Source {
  selector: string;
  style: Style;
  userAgent: boolean;
  line?: number | undefined;
  column?: number | undefined;
}

function sources(rules: Match[] | undefined, inline: Style | undefined): Source[] {
  const found: Source[] = (rules ?? []).map(({ rule, matchingSelectors }) => {
    const selector = rule.selectorList.selectors[matchingSelectors[0] ?? 0];
    return {
      selector: selector?.text ?? rule.selectorList.text,
      style: rule.style,
      userAgent: rule.origin === "user-agent",
      line: (selector?.range ?? rule.style.range)?.startLine,
      column: (selector?.range ?? rule.style.range)?.startColumn,
    };
  });
  if (inline) found.push({ selector: "style attribute", style: inline, userAgent: false });
  return found;
}

const usable = (property: Property) => !property.disabled && property.parsedOk !== false;

function declared(source: Source, name: string): Property | undefined {
  const all = source.style.cssProperties.filter(usable);
  const direct = all.findLast((property) => property.name === name);
  if (direct) return direct;
  const short = all.findLast((property) =>
    property.longhandProperties?.some((part) => part.name === name),
  );
  return short?.longhandProperties?.find((part) => part.name === name);
}

async function place(source: Source, sheets: Sheets, maps: SourceMaps): Promise<string> {
  if (source.userAgent) return "browser default";
  const header = source.style.styleSheetId ? sheets.get(source.style.styleSheetId) : undefined;
  if (!header || source.line === undefined) return "";
  if (header.sourceMapURL) {
    const map = await maps.map(header.sourceMapURL, header.sourceURL);
    const hit = map && originalPosition(map, source.line, source.column ?? 0);
    if (hit) return `${hit.source}:${hit.line + 1}`;
  }
  const line = source.line + header.startLine + 1;
  return `${header.isInline ? "<style> in " : ""}${fileName(header.sourceURL) || "constructed sheet"}:${line}`;
}

const quad = (model: Box) => {
  const side = (outer: number[], inner: number[]) => {
    const [top, right, bottom, left] = [
      (inner[1] ?? 0) - (outer[1] ?? 0),
      (outer[2] ?? 0) - (inner[2] ?? 0),
      (outer[5] ?? 0) - (inner[5] ?? 0),
      (inner[0] ?? 0) - (outer[0] ?? 0),
    ].map((value) => Math.round(value));
    return top || right || bottom || left ? `${top} ${right} ${bottom} ${left}` : "";
  };
  const sides = [
    ["margin", side(model.margin, model.border)],
    ["border", side(model.border, model.padding)],
    ["padding", side(model.padding, model.content)],
  ].flatMap(([name, value]) => (value ? [`${name} ${value}`] : []));
  const at = `${Math.round(model.border[0] ?? 0)},${Math.round(model.border[1] ?? 0)}`;
  return [`${model.width}x${model.height} at ${at}`, ...sides].join("; ");
};

// ponytail: the order of matched rules is taken as the cascade; reversed layer order for
// !important declarations is not modelled.
export async function styles(
  page: Page,
  cdp: CDPSession,
  handle: ElementHandle,
  { properties, state }: { properties?: string[] | undefined; state?: PseudoState | undefined },
): Promise<string> {
  const sheets = await stylesheets(cdp);
  const node = await nodeId(cdp, handle);
  if (state) await cdp.send("CSS.forcePseudoState", { nodeId: node, forcedPseudoClasses: [state] });
  try {
    const element = (await handle.evaluate(pageFunction(DESCRIBE))) as {
      name: string;
      hidden: string;
    };
    const box = await cdp.send("DOM.getBoxModel", { nodeId: node }).catch(() => undefined);
    const { computedStyle } = await cdp.send("CSS.getComputedStyleForNode", { nodeId: node });
    const matched = await cdp.send("CSS.getMatchedStylesForNode", { nodeId: node });
    const computed = new Map(computedStyle.map((item) => [item.name, item.value]));
    const own = sources(matched.matchedCSSRules, matched.inlineStyle);
    const names = properties?.length
      ? properties
      : [
          ...new Set([
            ...ALWAYS,
            ...own
              .filter((source) => !source.userAgent)
              .flatMap((source) =>
                source.style.cssProperties
                  .filter((item) => usable(item) && item.range !== undefined)
                  .map((item) => item.name),
              ),
          ]),
        ];
    const maps = new SourceMaps(page);
    const describe = async (source: Source, name: string): Promise<Declaration | undefined> => {
      const property = declared(source, name);
      if (!property) return undefined;
      const where = await place(source, sheets, maps);
      return {
        userAgent: source.userAgent,
        value: property.value,
        important: Boolean(property.important) || property.value.includes("!important"),
        from: `${source.selector}${where ? ` (${where})` : ""}`,
      };
    };
    const lines = [
      `${element.name}${state ? ` with :${state}` : ""}: ${
        box
          ? quad(box.model)
          : `not rendered${element.hidden ? `, ${element.hidden} has display: none` : ""}`
      }`,
    ];
    for (const name of names.slice(0, SHOWN)) {
      const chain = (await Promise.all(own.map((source) => describe(source, name)))).filter(
        (item) => item !== undefined,
      );
      const winner = chain.findLast((item) => item.important) ?? chain.at(-1);
      let from = winner?.from;
      let written = winner?.value;
      if (!winner && INHERITED.has(name))
        for (const parent of matched.inherited ?? []) {
          const up = (
            await Promise.all(
              sources(parent.matchedCSSRules, parent.inlineStyle)
                .filter((source) => !source.userAgent)
                .map((source) => describe(source, name)),
            )
          ).findLast((item) => item !== undefined);
          if (!up) continue;
          from = `inherited, ${up.from}`;
          written = up.value;
          break;
        }
      const value = computed.get(name) ?? written ?? "(unknown property)";
      const note =
        written && written !== value && written.includes("var(") ? ` written ${written}` : "";
      lines.push(`${name}: ${clip(value, 120)}${note}${from ? `  <- ${from}` : "  (initial)"}`);
      const beaten = chain.filter((item) => item !== winner && !item.userAgent);
      for (const lost of beaten.reverse().slice(0, 3))
        lines.push(`    overrides ${lost.from}: ${clip(lost.value, 60)}`);
    }
    if (names.length > SHOWN)
      lines.push(`${names.length - SHOWN} more properties are set; ask for them in properties.`);
    return lines.join("\n");
  } finally {
    if (state) await cdp.send("CSS.forcePseudoState", { nodeId: node, forcedPseudoClasses: [] });
  }
}
