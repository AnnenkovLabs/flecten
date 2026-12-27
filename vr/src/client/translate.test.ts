import { expect, test } from "bun:test";
import type { AgentEvent } from "../contracts";
import { createTranslator } from "./translate";

test("a run that fails is reported as finished once", () => {
  const events: AgentEvent[] = [];
  const translator = createTranslator(
    (event) => events.push(event),
    () => "",
  );
  translator.focus("s_1");
  translator.event({ type: "session.started", sessionId: "s_1", role: "talker", prompt: "hi" });
  translator.event({ type: "error", sessionId: "s_1", code: "provider", message: "no model" });
  translator.event({
    type: "session.finished",
    sessionId: "s_1",
    result: { pass: false, stopReason: "error" },
  });
  expect(events.filter((event) => event.type === "finished")).toEqual([
    { type: "finished", ok: false },
  ]);
});

test("an answer the computer did not take brings its card back", () => {
  const events: AgentEvent[] = [];
  const translator = createTranslator(
    (event) => events.push(event),
    () => "",
  );
  translator.focus("s_1");
  const question = {
    id: "q1",
    createdAt: 1,
    questions: [
      {
        id: "a",
        header: "Which",
        question: "Which ones?",
        multiple: true,
        options: [{ label: "Red", description: "The warm one" }, { label: "Blue" }],
      },
    ],
  };
  translator.event({ type: "question.requested", sessionId: "s_1", question });
  const reply = translator.answer("q1#0", { ids: ["0", "1"] })!;
  expect(reply.command.answers).toEqual([{ id: "a", values: ["Red", "Blue"] }]);
  reply.failed();
  const cards = events.filter((event) => event.type === "card");
  expect(cards.map((event) => event.card.id)).toEqual(["q1#0", "q1#0"]);
  expect(cards[1]!.card.detail).toBe("Red: The warm one");
  translator.event({ type: "question.resolved", sessionId: "s_1", resolution: { id: "q1" } });
  events.length = 0;
  reply.failed();
  expect(events).toEqual([]);
});
