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
