/** Deterministic reviewer: objects to the first result and accepts an answered objection. */
export function freshLookReply(body) {
  const system = body.messages?.find((message) => message?.role === "system")?.content ?? "";
  if (!system.includes("# Fresh look")) return undefined;
  const answered = body.messages.some(
    (message) => message.role === "user" && String(message.content).includes("Earlier objection"),
  );
  return JSON.stringify(
    answered
      ? { verdict: "agree", reason: "" }
      : { verdict: "disagree", reason: "В гараже нет ворот." },
  );
}
