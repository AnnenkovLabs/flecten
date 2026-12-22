/** The part of a copied document's style that says what a run of text is. */
export interface Declarations {
  [property: string]: string;
}

export interface Rule {
  tag: string;
  classes: string[];
  declarations: Declarations;
}

export function parseDeclarations(css: string): Declarations {
  const result: Declarations = {};
  for (const part of css.split(";")) {
    const colon = part.indexOf(":");
    if (colon < 0) continue;
    const value = part
      .slice(colon + 1)
      .replace("!important", "")
      .trim();
    result[part.slice(0, colon).trim().toLowerCase()] = value.toLowerCase();
  }
  return result;
}

/**
 * Office suites style their cells and runs with `tag`, `.class` and `tag.class` rules. Anything more
 * elaborate (descendants, ids, at-rules) does not carry formatting there and is skipped.
 */
export function parseStyleSheet(css: string): Rule[] {
  const rules: Rule[] = [];
  const plain = css.replace("<!--", "").replace("-->", "");
  let at = 0;
  while (at < plain.length) {
    const open = plain.indexOf("{", at);
    const end = open < 0 ? -1 : plain.indexOf("}", open);
    if (end < 0) break;
    let selectors = plain.slice(at, open);
    for (let comment = selectors.indexOf("/*"); comment >= 0; comment = selectors.indexOf("/*")) {
      const close = selectors.indexOf("*/", comment + 2);
      selectors = selectors.slice(0, comment) + (close < 0 ? "" : selectors.slice(close + 2));
    }
    const declarations = parseDeclarations(plain.slice(open + 1, end));
    for (const selector of selectors.split(",")) {
      const [tag = "", ...classes] = selector.trim().split(".");
      if (tag.startsWith("@") || selector.trim().includes(" ")) continue;
      rules.push({ tag: tag.toLowerCase(), classes, declarations });
    }
    at = end + 1;
  }
  // Class rules win over tag rules, like their specificity says.
  return rules.sort((a, b) => a.classes.length - b.classes.length);
}

export function computedDeclarations(
  rules: readonly Rule[],
  tag: string,
  classes: readonly string[],
  inline: string,
): Declarations {
  const result: Declarations = {};
  for (const rule of rules) {
    if (rule.tag && rule.tag !== tag) continue;
    if (!rule.classes.every((name) => classes.includes(name))) continue;
    Object.assign(result, rule.declarations);
  }
  return Object.assign(result, parseDeclarations(inline));
}
