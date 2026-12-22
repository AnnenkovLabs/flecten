/** Reports what the person does in Flecten to Lines, in small batches. Off means nothing is read. */
import { untrack } from "svelte";
import type { LinesAction } from "../../../../shared/lines-activity";
import { baseName } from "../agent";
import { onAgentEvent, requestAgent } from "../desktop";
import type { RunStore } from "../run.svelte";
import { toast } from "../toast.svelte";
import { CONTROL, disabled, nameOf, regionOf, roleOf, stateOf } from "./activity-dom";
import { type LinesStore, messageOrigin } from "./store.svelte";

const BATCH = 50;
const WAIT_MS = 400;
type Action = Omit<LinesAction, "at" | "screen">;

export function watchActivity(lines: LinesStore, run: RunStore, screen: () => string) {
  const enabled = $derived(
    !!lines.data?.lines.length && lines.data.settings.enabled && lines.data.settings.awareness,
  );
  const project = () => (run.info?.projectRoot ? baseName(run.info.projectRoot) : undefined);
  const lineSession = (id?: string) => !!id && !!lines.data?.lines.some((l) => l.sessionId === id);

  let queue: LinesAction[] = [];
  let timer: ReturnType<typeof setTimeout> | undefined;
  function flush() {
    timer = undefined;
    const actions = queue.splice(0, BATCH);
    if (!actions.length) return;
    const { device } = messageOrigin();
    void requestAgent({ type: "lines.actions", device, now: Date.now(), actions }, 10_000).catch(
      () => undefined,
    );
    if (queue.length) timer = setTimeout(flush, WAIT_MS);
  }
  function record(action: Action) {
    queue.push({ ...action, at: Date.now(), screen: untrack(screen).slice(0, 80) });
    timer ??= setTimeout(flush, WAIT_MS);
  }

  /** A press on a control, or on one that is disabled: that is what people ask about. */
  function press(element: Element) {
    const action: Action = {
      kind: "press",
      name: nameOf(element),
      role: roleOf(element).slice(0, 40),
      ...(regionOf(element) ? { region: regionOf(element) } : {}),
      ...(disabled(element) ? { disabled: true } : {}),
    };
    // The app sets the new state while handling the press.
    setTimeout(() => {
      const state = action.disabled ? undefined : stateOf(element);
      record({ ...action, ...(state ? { state } : {}) });
    });
  }
  const controlAt = (event: Event) =>
    event.target instanceof Element ? event.target.closest(CONTROL) : null;
  function clicked(event: Event) {
    const element = controlAt(event);
    // Selects report their choice on change; native disabled controls never get a click.
    if (element && element.tagName !== "SELECT" && !element.matches(":disabled")) press(element);
  }
  function changed(event: Event) {
    const element = controlAt(event);
    if (element?.tagName === "SELECT") press(element);
  }
  function down(event: Event) {
    const target = event.target instanceof Element ? event.target : null;
    const element = target?.closest(CONTROL) ?? target?.closest("label")?.control;
    if (element?.matches(":disabled")) press(element);
  }

  $effect(() => {
    if (!enabled) return;
    const listeners = [
      ["click", clicked],
      ["change", changed],
      ["pointerdown", down],
    ] as const;
    for (const [type, listener] of listeners) document.addEventListener(type, listener, true);
    const seen = new Set(untrack(() => toast.items.map((item) => item.id)));
    const stopToasts = $effect.root(() => {
      $effect(() => {
        for (const item of toast.items) {
          if (seen.has(item.id)) continue;
          seen.add(item.id);
          if (item.tone !== "error") continue;
          const root = untrack(() => run.info?.projectRoot);
          record({
            kind: "error",
            name: item.text.slice(0, 300),
            ...(root ? { project: root } : {}),
          });
        }
      });
    });
    const stopEvents = onAgentEvent((event) => {
      if (
        event.type !== "error" &&
        event.type !== "session.started" &&
        event.type !== "session.finished"
      )
        return;
      // Only what is on screen was shown to them.
      const id = event.sessionId;
      if (id && id !== untrack(() => run.activeTask)) return;
      if (event.type === "error") {
        const root = untrack(() => run.info?.projectRoot);
        record({
          kind: "error",
          name: event.message.slice(0, 300),
          ...(id ? { sessionId: id } : {}),
          ...(root ? { project: root } : {}),
        });
        return;
      }
      if (lineSession(id)) return;
      if (event.type === "session.started") {
        if (!event.internal && !event.resumed && !event.continuation)
          record({ kind: "run", name: "started" });
        return;
      }
      const { stopReason } = event.result;
      if (stopReason === "stopped") record({ kind: "run", name: "stopped" });
      if (stopReason === "error") record({ kind: "run", name: "failed" });
    });
    return () => {
      for (const [type, listener] of listeners) document.removeEventListener(type, listener, true);
      stopToasts();
      stopEvents();
      clearTimeout(timer);
      timer = undefined;
      queue = [];
    };
  });

  // Screens, projects and chats as they open. The first look is the baseline, not an action.
  let last: { screen: string; project: string | undefined; chat: string } | undefined;
  $effect(() => {
    // Inside Lines the run points at the Lines home, which is no project of theirs.
    const now = {
      screen: screen(),
      project: lines.inside ? last?.project : project(),
      chat: lines.inside ? "" : run.activeTask,
    };
    const before = last;
    last = now;
    if (!enabled || !before) return;
    untrack(() => {
      if (now.screen !== before.screen) record({ kind: "open", name: "the screen " + now.screen });
      if (now.project && now.project !== before.project)
        record({ kind: "open", name: `the project "${now.project}"` });
      if (now.chat && now.chat !== before.chat && run.title)
        record({ kind: "open", name: `the chat "${run.title.slice(0, 80)}"` });
    });
  });
}
