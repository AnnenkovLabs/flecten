import type { ElementHandle } from "playwright-core";
import { pageFunction } from "./devtools/format";
import type { OutlineLine } from "./outline";
import type { Step } from "./steps";
import type { SessionTab } from "./tab";

/** Why a step failed, what is there instead, and what to try next. */

const MARK = "data-flecten-cover";
const SHOWN = 600;

/** The outermost element over the middle of the target that does not contain it. */
const COVER = pageFunction(`(element) => {
  const box = element.getBoundingClientRect();
  if (!box.width || !box.height) return "hidden";
  const x = box.left + box.width / 2;
  const y = box.top + box.height / 2;
  let top = element.ownerDocument.elementFromPoint(x, y);
  if (!top || top === element || element.contains(top) || top.contains(element)) return null;
  while (top.parentElement && !top.parentElement.contains(element)) top = top.parentElement;
  return top;
}`);

async function coveredBy(tab: SessionTab, ref: string): Promise<string | undefined> {
  const handle = await tab.locator(ref).elementHandle({ timeout: 1_000 });
  if (!handle) return undefined;
  const found = await handle.evaluateHandle(COVER);
  const element = found.asElement() as ElementHandle | null;
  if (!element) {
    return (await found.jsonValue()) === "hidden" ? `${ref} is not visible.` : undefined;
  }
  const frame = await element.ownerFrame();
  if (!frame) return undefined;
  await element.evaluate(pageFunction(`(node) => node.setAttribute("${MARK}", "")`));
  try {
    const yaml = await frame.locator(`[${MARK}]`).ariaSnapshot({ mode: "ai", timeout: 2_000 });
    const what = yaml.length > SHOWN ? `${yaml.slice(0, SHOWN)}\n...` : yaml;
    return `${ref} is covered by this, which has to be closed or answered first:\n${what}`;
  } finally {
    const unmark = pageFunction(`(node) => node.removeAttribute("${MARK}")`);
    await element.evaluate(unmark).catch(() => undefined);
  }
}

/** Elements like the one the ref pointed at: same role first, then words of its name. */
function closest(old: OutlineLine | undefined, now: readonly OutlineLine[]): OutlineLine[] {
  const name = (line: OutlineLine | undefined) =>
    line?.text.toLowerCase().split('"')[1]?.split(" ") ?? [];
  const words = new Set(name(old));
  const score = (line: OutlineLine) =>
    (line.role === old?.role ? 2 : 0) + name(line).filter((word) => words.has(word)).length * 3;
  return now
    .filter((line) => line.ref && score(line) > 0)
    .sort((a, b) => score(b) - score(a))
    .slice(0, 5);
}

export async function explainFailure(tab: SessionTab, step: Step, error: unknown): Promise<string> {
  if (tab.dialog) return `${tab.dialogText()} Answer it with a \`dialog\` step.`;
  const reason = (error instanceof Error ? error.message : String(error)).split("\n")[0] ?? "";
  const ref = step.ref;
  if (!ref) return `${reason}\nCall browser_look to see the page.`;
  try {
    if (!(await tab.locator(ref).count())) {
      const old = tab.seen.find((line) => line.ref === ref);
      const near = closest(old, await tab.outline());
      const list = near.length
        ? `Closest now:\n${near.map((line) => line.text).join("\n")}`
        : "Call browser_look for the current refs.";
      return `There is no ${ref} on the page now. ${list}`;
    }
    const cover = await coveredBy(tab, ref);
    // The scoped snapshot above moved the refs to that part, so take the whole page again.
    await tab.outline();
    if (cover) return cover;
    if (await tab.locator(ref).isDisabled({ timeout: 1_000 }))
      return `${ref} is disabled. Something has to be filled or chosen first; browser_look shows the form.`;
  } catch {
    // The page changed while looking; the reason below still holds.
  }
  const inside = ref.startsWith("f") ? " It is inside a frame." : "";
  return `${reason}${inside}\nCall browser_look with \`ref\` ${ref} to see it.`;
}
