/** What a press was on, read from the DOM and its ARIA names. Never a typed value or a selection. */

export const CONTROL =
  "button,a[href],summary,select,input[type=checkbox],input[type=radio],input[type=button],input[type=submit],input[type=reset],input[type=file],[role=button],[role=link],[role=menuitem],[role=menuitemcheckbox],[role=menuitemradio],[role=option],[role=tab],[role=switch],[role=checkbox],[role=radio],[role=treeitem]";
/** Text in here is a message, a file or terminal output: only labels the app wrote are read. */
const CONTENT =
  ".markdown,.bubble,.monaco-editor,.cm-editor,.xterm,[contenteditable]:not([contenteditable=false])";
/** Where even the label is made of such content, so nothing but the role is kept. */
const PRIVATE = "[data-private]";
const REGION =
  "dialog,[role=dialog],[role=alertdialog],[role=menu],[role=listbox],[role=tablist],[role=toolbar],[role=region],[role=group],nav,aside,section,main,form,[data-harness-region]";
const NAME_LIMIT = 80;

const clean = (text: string | null | undefined) =>
  (text ?? "").split(/\s+/).join(" ").trim().slice(0, NAME_LIMIT);

function labelledBy(element: Element) {
  const ids = element.getAttribute("aria-labelledby")?.split(" ") ?? [];
  return ids.map((id) => element.ownerDocument.getElementById(id)?.textContent ?? "").join(" ");
}

export function nameOf(element: Element) {
  if (element.closest(PRIVATE)) return "";
  const own = clean(element.getAttribute("aria-label")) || clean(labelledBy(element));
  if (own) return own;
  const label = (element as HTMLInputElement).labels?.[0];
  // A label may wrap its control: a select's options are not its name.
  const inside = element.textContent ?? "";
  if (label) return clean((label.textContent ?? "").split(inside || "\0").join(" "));
  const text = element.tagName === "SELECT" || element.closest(CONTENT) ? "" : clean(inside);
  return (
    text || clean(element.getAttribute("title")) || clean(element.getAttribute("data-tooltip"))
  );
}

export function roleOf(element: Element) {
  const role = element.getAttribute("role");
  if (role) return role;
  if (element.tagName === "A") return "link";
  if (element.tagName === "SELECT") return "choice";
  const type = element.tagName === "INPUT" ? (element as HTMLInputElement).type : "";
  return type === "checkbox" || type === "radio" ? type : "button";
}

/** The nearest labelled region or dialog around the control. */
export function regionOf(element: Element) {
  for (
    let node = element.parentElement?.closest(REGION);
    node;
    node = node.parentElement?.closest(REGION)
  ) {
    const dialog = node.matches("dialog,[role=dialog],[role=alertdialog]");
    const label =
      clean(node.getAttribute("aria-label")) ||
      clean(labelledBy(node)) ||
      clean(node.getAttribute("data-harness-region")) ||
      (dialog ? clean(node.querySelector("h1,h2")?.textContent) : "");
    if (label) return label;
  }
  return undefined;
}

/** The new state of a switch or a choice, read after the app reacted to the press. */
export function stateOf(element: Element) {
  if (element.tagName === "SELECT")
    return clean((element as HTMLSelectElement).selectedOptions[0]?.textContent);
  const input = element as HTMLInputElement;
  if (input.type === "checkbox" || input.type === "radio") return input.checked ? "on" : "off";
  const checked = element.getAttribute("aria-checked") ?? element.getAttribute("aria-pressed");
  if (checked) return checked === "true" ? "on" : "off";
  if (element.getAttribute("aria-selected") === "true") return "selected";
  const expanded = element.getAttribute("aria-expanded");
  if (expanded) return expanded === "true" ? "open" : "closed";
  return undefined;
}

export function disabled(element: Element) {
  return element.matches(":disabled") || element.getAttribute("aria-disabled") === "true";
}
