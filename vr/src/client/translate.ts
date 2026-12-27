import type { AgentEvent, CardChoice } from "../contracts";
import { t } from "../text";
import { type Asking, answerQuestion, approvalCard, cardId, questionCard } from "./cards";
import { addChanges } from "./changes";
import { type PictureRefs, SessionEvent, type State } from "./events";
import { describe, isCheck } from "./labels";
import { addPicture, createWork, rememberTurn, type Work } from "./materials";
import { createSentences, speakable } from "./sentences";

export interface Answer {
  command: Record<string, unknown>;
  failed(): void;
}

export interface Translator {
  /** A live protocol message. Replayed history must never be passed here. */
  event(message: unknown): void;
  /** Cards and run state read back after opening a chat or losing the stream. */
  restore(state: State): void;
  /** Another chat is now current. */
  focus(sessionId: string): void;
  /** The card leaves at once; `failed` brings it back when the computer did not take the answer. */
  answer(card: string, choice: CardChoice): Answer | undefined;
  readonly running: boolean;
  readonly work: Work;
}

export function createTranslator(
  emit: (event: AgentEvent) => void,
  picture: (sessionId: string, id: string) => string,
): Translator {
  const sentences = createSentences();
  const approvals = new Map<string, Parameters<typeof approvalCard>[0]>();
  const questions = new Map<string, Asking>();
  const tools = new Map<string, { label: string; file?: string }>();
  const subagents = new Map<string, { id: string; name: string }>();
  let session = "";
  let work = createWork();
  let question = "";
  let turn = 0;
  let top = false;
  let worker = false;
  let streaming = false;
  let worked = false;
  /** A failure is told once: the daemon sends `error` and then `session.finished`. */
  let failed = false;
  let translated = false;
  let phase: "idle" | "talking" | "working" = "idle";

  const turnId = () => `${session}:${turn}`;
  function settle(): void {
    const next =
      worker || tools.size > 0 || (top && worked && !streaming)
        ? "working"
        : top || streaming
          ? "talking"
          : "idle";
    if (next === phase) return;
    phase = next;
    emit({ type: "phase", phase });
  }
  const say = (list: string[]) => {
    for (const text of list) emit({ type: "sentence", turn: turnId(), text });
  };
  const helpers = () => emit({ type: "subagents", list: [...subagents.values()] });

  function pictures(list: PictureRefs, sessionId: string, about: string): void {
    for (const one of list ?? [])
      if (one.mediaType.startsWith("image/"))
        addPicture(work, picture(sessionId, one.id), one.name, about);
  }

  function request(prompt: string): void {
    question = prompt;
    work = createWork();
  }

  function closeCard(id: string): void {
    if (approvals.delete(id)) emit({ type: "card.closed", id });
    const asking = questions.get(id);
    if (!asking) return;
    questions.delete(id);
    emit({ type: "card.closed", id: cardId(asking) });
  }

  function approval(one: Parameters<typeof approvalCard>[0]): void {
    if (approvals.has(one.id)) return;
    approvals.set(one.id, one);
    emit({ type: "card", card: approvalCard(one) });
  }

  function ask(one: Asking["question"]): void {
    if (questions.has(one.id)) return;
    const asking: Asking = { question: one, answers: [] };
    questions.set(one.id, asking);
    emit({ type: "card", card: questionCard(asking) });
  }

  function handle(raw: unknown, nested: "worker" | "subagent" | undefined): void {
    const parsed = SessionEvent.safeParse(raw);
    if (!parsed.success) return;
    const event = parsed.data;
    const own = event.sessionId ?? session;
    if (!nested && own !== session) return;
    switch (event.type) {
      case "worker.event":
        handle(event.event, "worker");
        return;
      case "subagent.event":
        handle(event.event, "subagent");
        return;
      case "session.started":
        if (nested === "subagent") return;
        if (nested) worker = true;
        else {
          top = true;
          failed = false;
          if (!event.internal && !event.continuation) {
            request(event.prompt);
            pictures(event.attachments, own, "sent by the person");
          }
        }
        break;
      case "session.finished": {
        if (nested === "subagent") return;
        if (nested) worker = false;
        else {
          top = false;
          streaming = false;
          say(sentences.finish());
          const stopped = event.result.stopReason === "cancelled";
          if (!worker && !failed && (worked || !event.result.pass)) {
            worked = false;
            emit({ type: "finished", ok: event.result.pass && !stopped });
          }
        }
        break;
      }
      case "session.state":
        if (nested) return;
        top = event.state.running;
        break;
      case "steer.applied":
        if (nested) return;
        question = event.text;
        pictures(event.attachments, own, "sent by the person");
        break;
      case "input.translated":
        if (!nested) translated = true;
        break;
      case "message.delta":
        if (nested) return;
        if (!streaming) turn++;
        streaming = true;
        // With translation on, the stream is English; the person hears the translated text at the end.
        if (!translated) say(sentences.push(event.text));
        break;
      case "message.reset":
        if (nested) return;
        sentences.reset();
        break;
      case "message.finished": {
        if (nested) return;
        const shown = event.display ?? event;
        const full = [shown.text, shown.summary].filter(Boolean).join("\n\n");
        if (!streaming) turn++;
        if (translated) sentences.discard();
        const said = speakable(full);
        say(sentences.finish(said ? full : ""));
        streaming = false;
        if (event.toolCalls.length === 0 && said) {
          rememberTurn(turnId(), work);
          emit({ type: "answer", chat: session, turn: turnId(), question, text: said });
        }
        break;
      }
      case "tool.started": {
        const what = describe(event.call);
        if (!what) return;
        tools.set(event.call.id, what);
        worked = true;
        emit({ type: "action", id: event.call.id, state: "running", ...what });
        break;
      }
      case "tool.explained": {
        const what = tools.get(event.callId);
        if (!what) return;
        what.label = event.explanation;
        emit({ type: "action", id: event.callId, state: "running", ...what });
        break;
      }
      case "tool.finished": {
        const { call, result } = event;
        addChanges(work.changes, result.data);
        const what = tools.get(call.id) ?? describe(call);
        pictures(result.attachments, own, what?.label ?? call.name);
        if (isCheck(call)) emit({ type: "tests", passed: result.ok });
        if (!tools.delete(call.id) || !what) return;
        emit({ type: "action", id: call.id, state: result.ok ? "done" : "failed", ...what });
        break;
      }
      case "notice.applied":
        pictures(event.attachments, own, "picture from a tool");
        return;
      case "approval.requested":
        approval(event.approval);
        return;
      case "approval.resolved":
        closeCard(event.id);
        return;
      case "question.requested":
        ask(event.question);
        return;
      case "question.resolved":
        closeCard(event.resolution.id);
        return;
      case "subagent.started":
        subagents.set(event.subagent.id, { id: event.subagent.id, name: event.subagent.name });
        helpers();
        return;
      case "subagent.finished":
        subagents.delete(event.id);
        helpers();
        return;
      case "error":
        if (nested || event.code === "invalid_input") return;
        top = false;
        streaming = false;
        worked = false;
        tools.clear();
        sentences.discard();
        failed = true;
        emit({ type: "finished", ok: false });
        break;
    }
    settle();
  }

  return {
    event: (message) => handle(message, undefined),
    restore(state) {
      if (state.sessionId !== session) return;
      top = state.running;
      if (!top) {
        worker = false;
        tools.clear();
        streaming = false;
      }
      // A partly streamed sentence from before the gap is gone; do not glue it to what follows.
      sentences.reset();
      const pending = new Set([
        ...state.approvals.map((one) => one.id),
        ...(state.questions ?? []).map((one) => one.id),
      ]);
      for (const id of [...approvals.keys(), ...questions.keys()])
        if (!pending.has(id)) closeCard(id);
      for (const one of state.approvals) approval(one);
      for (const one of state.questions ?? []) ask(one);
      settle();
    },
    focus(next) {
      for (const id of [...approvals.keys(), ...questions.keys()]) closeCard(id);
      session = next;
      work = createWork();
      question = "";
      top = worker = streaming = worked = translated = false;
      tools.clear();
      subagents.clear();
      sentences.discard();
      helpers();
      settle();
    },
    answer(card, choice) {
      const approving = approvals.get(card);
      if (approving) {
        emit({ type: "card.closed", id: card });
        const decision = choice.id === "allow" ? "allow_once" : "deny";
        return {
          command: {
            type: "approval.respond",
            id: card,
            decision: choice.id === "allow_session" ? choice.id : decision,
            ...(choice.text ? { feedback: choice.text } : {}),
          },
          // Still in the map: the computer has not said that it is settled.
          failed() {
            if (approvals.has(card)) emit({ type: "card", card: approvalCard(approving) });
          },
        };
      }
      const asking = [...questions.values()].find((one) => cardId(one) === card);
      if (!asking) return undefined;
      emit({ type: "card.closed", id: card });
      const given = asking.answers.length;
      const command = answerQuestion(asking, choice);
      if (!command) {
        emit({ type: "card", card: questionCard(asking) });
        return undefined;
      }
      return {
        command,
        failed() {
          if (questions.get(asking.question.id) !== asking) return;
          asking.answers.length = given;
          emit({ type: "card", card: questionCard(asking) });
        },
      };
    },
    get running() {
      return top;
    },
    get work() {
      return work;
    },
  };
}
