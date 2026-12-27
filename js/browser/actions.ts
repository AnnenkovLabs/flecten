import { setTimeout as sleep } from "node:timers/promises";
import type { Locator, Page } from "playwright-core";
import type { Released } from "./control";
import { pageFunction } from "./devtools/format";
import { explainFailure } from "./explain";
import type { Step } from "./steps";
import type { SessionTab } from "./tab";

/** The steps of `browser_act`, one after another, stopping at the first failure. */

const STEP_MS = 10_000;
const WAIT_MS = 30_000;
const QUIET_MS = 300;
const SETTLE_MS = 5_000;

/** Resolves true once the document did not change for a while, false after a second. */
const DOM_QUIET = pageFunction(`(quiet) => new Promise((resolve) => {
  let timer = setTimeout(() => done(true), quiet);
  const limit = setTimeout(() => done(false), 1000);
  const observer = new MutationObserver(() => {
    clearTimeout(timer);
    timer = setTimeout(() => done(true), quiet);
  });
  const done = (value) => {
    clearTimeout(timer);
    clearTimeout(limit);
    observer.disconnect();
    resolve(value);
  };
  observer.observe(document, { subtree: true, childList: true, attributes: true, characterData: true });
})`);

export interface StepContext {
  tab: SessionTab;
  signal: AbortSignal;
  /** Shows the person what happens now. */
  report(step: { do: string; subject?: string; x?: number; y?: number }): void;
  /** Asks the person to take control and do something on the page. */
  handoff(kind: NonNullable<Step["ask"]>, text: string): Promise<Released>;
  /** What the page now waits for that no step can give, such as a passkey. */
  asks(): string | undefined;
  /** Whether the person has taken control, and the moment they do. */
  taken(): boolean;
  onTake(listener: () => void): () => void;
}

/** Waits until the page stopped changing and loading, at most five seconds. */
export async function settle(tab: SessionTab, signal: AbortSignal): Promise<void> {
  const end = Date.now() + SETTLE_MS;
  while (Date.now() < end && !signal.aborted && !tab.dialog) {
    // A navigation destroys the document under the observer; that is not quiet yet.
    const quiet = await Promise.race([
      tab.page.evaluate(DOM_QUIET, QUIET_MS).catch(() => false),
      sleep(1_500, false),
    ]);
    if (quiet && !tab.inflight.size && Date.now() - tab.lastRequest >= QUIET_MS) return;
    await sleep(100);
  }
}

async function center(locator: Locator): Promise<{ x: number; y: number } | undefined> {
  const box = await locator.boundingBox({ timeout: 500 }).catch(() => null);
  return box
    ? { x: Math.round(box.x + box.width / 2), y: Math.round(box.y + box.height / 2) }
    : undefined;
}

async function announce(context: StepContext, step: Step): Promise<void> {
  const { tab } = context;
  const name = tab.seen.find((line) => line.ref === step.ref)?.text.split('"')[1];
  // What gets typed may be private, so only the place of typing is shown.
  const subject = step.do === "press" ? step.key : name;
  const at =
    step.x !== undefined && step.y !== undefined
      ? { x: step.x, y: step.y }
      : step.ref && !tab.dialog
        ? await center(tab.locator(step.ref))
        : undefined;
  context.report({
    do: step.do,
    ...(subject ? { subject: subject.slice(0, 200) } : {}),
    ...at,
  });
}

/** The person took control: this step and the ones after it do not happen. */
class Taken extends Error {}

/** Races a part that only waits; nothing in it may change the page. */
async function waiting<T>(context: StepContext, work: Promise<T>): Promise<T> {
  work.catch(() => undefined);
  const taken = Promise.withResolvers<never>();
  taken.promise.catch(() => undefined);
  const stop = () => taken.reject(new Taken());
  const off = context.onTake(stop);
  try {
    if (context.taken()) stop();
    return await Promise.race([work, taken.promise]);
  } finally {
    off();
  }
}

/** Waits until the element takes input, without touching it. */
async function ready(context: StepContext, locator: Locator, editable: boolean): Promise<void> {
  const end = Date.now() + STEP_MS;
  const check = async () => {
    const options = { timeout: 1_000 };
    if (!(await locator.count())) return false;
    return editable ? locator.isEditable(options) : locator.isEnabled(options);
  };
  // Past the limit the action itself says what is wrong.
  while (
    !(await waiting(
      context,
      check().catch(() => false),
    )) &&
    Date.now() < end
  )
    await waiting(context, sleep(100));
}

/** Whether a document of the tab shows the text; unknown while the page itself is replaced. */
async function visible(page: Page, text: string): Promise<boolean | undefined> {
  const counts = await Promise.all(
    page.frames().map((frame) => {
      // A frame inside may be gone or closed to scripts; the page itself has to answer.
      const none = frame === page.mainFrame() ? undefined : 0;
      const count = frame.getByText(text).filter({ visible: true }).count();
      return Promise.race([count.catch(() => none), sleep(1_000, none)]);
    }),
  );
  if (counts.some(Boolean)) return true;
  return counts.includes(undefined) ? undefined : false;
}

/** Waits for any visible copy of the text to appear, or for the last one to go. */
async function until(context: StepContext, text: string, shown: boolean): Promise<void> {
  const { page } = context.tab;
  const end = Date.now() + WAIT_MS;
  while ((await waiting(context, visible(page, text))) !== shown) {
    if (Date.now() >= end)
      throw new Error(
        `${JSON.stringify(text)} did not ${shown ? "appear" : "disappear"} in ${WAIT_MS / 1000}s.`,
      );
    await waiting(context, sleep(100, undefined, { signal: context.signal }));
  }
}

/** Puts the keyboard into the element, so that typing cannot go somewhere else. */
async function focus(context: StepContext, step: Step): Promise<void> {
  const target = context.tab.locator(step.ref ?? "");
  await ready(context, target, false);
  await target.focus({ timeout: STEP_MS });
  const held = pageFunction(`(element) => element.matches(":focus-within")`);
  if (!(await target.evaluate(held, undefined, { timeout: STEP_MS })))
    throw new Error(
      `${step.ref} does not take the keyboard, so nothing was typed. Click the field first, or name the field itself.`,
    );
}

async function upload(tab: SessionTab, locator: Locator, paths: string[]): Promise<void> {
  const timeout = STEP_MS;
  const input = await locator.evaluate(
    pageFunction(`(element) => element.localName === "input" && element.type === "file"`),
    undefined,
    { timeout },
  );
  if (input) return locator.setInputFiles(paths, { timeout });
  const chooser = tab.page.waitForEvent("filechooser", { timeout });
  chooser.catch(() => undefined);
  await locator.click({ timeout });
  await (await chooser).setFiles(paths, { timeout });
}

async function perform(context: StepContext, step: Step): Promise<string | undefined> {
  const { tab, signal } = context;
  const { page } = tab;
  const timeout = STEP_MS;
  const target = () => tab.locator(step.ref ?? "");
  switch (step.do) {
    case "click": {
      const options = {
        button: step.button ?? "left",
        clickCount: step.double ? 2 : 1,
        ...(step.keys ? { modifiers: step.keys } : {}),
        timeout,
      };
      // The trial waits until a click would land, so the person can still take over.
      await waiting(context, target().click({ ...options, trial: true }));
      await target().click(options);
      return;
    }
    case "fill":
      await ready(context, target(), true);
      await target().fill(step.text ?? "", { timeout });
      return;
    case "type":
      if (step.ref) await focus(context, step);
      for (const char of step.text ?? "") {
        if (context.taken()) throw new Taken();
        await page.keyboard.type(char);
      }
      return;
    case "press":
      if (!step.ref) return void (await page.keyboard.press(step.key ?? ""));
      await ready(context, target(), false);
      await target().press(step.key ?? "", { timeout });
      return;
    case "select":
      await ready(context, target(), false);
      await target().selectOption(step.options ?? [], { timeout });
      return;
    case "check":
      await waiting(context, target().setChecked(step.on ?? true, { timeout, trial: true }));
      await target().setChecked(step.on ?? true, { timeout });
      return;
    case "hover":
      await waiting(context, target().hover({ timeout, trial: true }));
      await target().hover({ timeout });
      return;
    case "drag": {
      const to = tab.locator(step.to ?? "");
      await waiting(context, target().dragTo(to, { timeout, trial: true }));
      await target().dragTo(to, { timeout });
      return;
    }
    case "scroll": {
      const size = page.viewportSize() ?? { width: 1280, height: 800 };
      if (!step.ref) {
        await page.mouse.move(size.width / 2, size.height / 2);
        await page.mouse.wheel(0, step.by ?? Math.round(size.height * 0.85));
        return;
      }
      await ready(context, target(), false);
      await target().scrollIntoViewIfNeeded({ timeout });
      if (step.by)
        await target().evaluate(pageFunction("(element, by) => element.scrollBy(0, by)"), step.by, {
          timeout,
        });
      return;
    }
    case "upload":
      await ready(context, target(), false);
      await upload(tab, target(), step.paths ?? []);
      return;
    case "wait": {
      const { text, gone, url, ms } = step;
      if (text) await until(context, text, true);
      if (gone) await until(context, gone, false);
      if (url)
        await waiting(
          context,
          page.waitForURL((address) => address.href.includes(url), { timeout: WAIT_MS }),
        );
      if (ms) await waiting(context, sleep(ms, undefined, { signal }));
      return;
    }
    case "dialog": {
      const dialog = tab.dialog;
      if (!dialog) throw new Error("No dialog is open.");
      tab.dialog = undefined;
      if (step.accept === false) await dialog.dismiss();
      else await dialog.accept(step.text);
      return;
    }
    case "point":
      await page.mouse.click(step.x ?? 0, step.y ?? 0);
      return;
    case "handoff": {
      const how = await context.handoff(step.ask ?? "other", step.text ?? "");
      if (how === "given") return "The person did what you asked and gave control back.";
      if (how === "declined") throw new Error("The person cannot do this. Take another route.");
      if (how === "closed") throw new Error("The browser was closed before the person did this.");
      throw new Error("Nobody did this in 30 minutes. Do other work, or say what is left.");
    }
  }
}

export interface StepsDone {
  done: number;
  /** Lines of Flecten itself about single steps. */
  notes: string[];
  /** The person took control before all steps were done. */
  taken: boolean;
  /** Why the first failing step failed; holds text of the page. */
  failure?: { index: number; step: Step; explanation: string };
}

export async function runSteps(context: StepContext, steps: readonly Step[]): Promise<StepsDone> {
  const { tab, signal } = context;
  const notes: string[] = [];
  let done = 0;
  for (const [index, step] of steps.entries()) {
    signal.throwIfAborted();
    if (context.taken()) return { done, notes, taken: true };
    const watch = tab.dialogOpens();
    const stopped = Promise.withResolvers<never>();
    const abort = () => stopped.reject(signal.reason);
    signal.addEventListener("abort", abort, { once: true });
    try {
      if (tab.dialog && step.do !== "dialog") throw new Error("A dialog is open.");
      await announce(context, step);
      // An action that opens a dialog only ends after the dialog is answered.
      const action = perform(context, step);
      action.catch(() => undefined);
      const note = await Promise.race([action, watch.opened, stopped.promise]);
      if (note) notes.push(note);
      done += 1;
      const asked = context.asks();
      if (asked) return { done, notes: [...notes, asked], taken: false };
    } catch (error) {
      signal.throwIfAborted();
      if (error instanceof Taken) return { done, notes, taken: true };
      const explanation = await explainFailure(tab, step, error);
      return { done, notes, taken: false, failure: { index, step, explanation } };
    } finally {
      watch.stop();
      signal.removeEventListener("abort", abort);
    }
  }
  await settle(tab, signal);
  // A slow page asks only after the last step.
  const asked = context.asks();
  return { done, notes: asked ? [...notes, asked] : notes, taken: false };
}
