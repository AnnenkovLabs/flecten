/** Deterministic child sessions: read once, acknowledge readiness, submit a typed report. */
export async function subagentReply(body, enabled, released) {
  if (!enabled) return undefined;
  const tools = body.tools?.map((tool) => tool.function?.name) ?? [];
  if (tools.includes("task")) return undefined;
  if (tools.includes("submit_report"))
    return {
      calls: [
        {
          id: "report",
          name: "submit_report",
          arguments: {
            summary: "Готов к работе. Файлы не изменялись.",
            files: ["README.md"],
            findings: [],
            openQuestions: [],
          },
        },
      ],
    };
  if (!body.messages?.some((message) => message.role === "tool"))
    return {
      calls: [
        { id: "child-read", name: "read", arguments: { path: "README.md" } },
        ...(tools.includes("agent_chat")
          ? [{ id: "child-list", name: "agent_chat", arguments: { operation: "list" } }]
          : []),
      ],
    };
  const roster = body.messages.find((m) => m.tool_call_id === "child-list");
  if (roster && !body.messages.some((m) => m.tool_call_id === "child-send")) {
    const peers = JSON.parse(roster.content.split("\n\n[time: ")[0]).filter(
      (entry) => entry.id !== "parent",
    );
    const recipient = peers.find((entry) => entry.name === "Kiki") ?? peers[0];
    if (recipient)
      return {
        calls: [
          {
            id: "child-send",
            name: "agent_chat",
            arguments: {
              operation: "send",
              id: recipient.id,
              message: "Проверяю README.md. Сообщу, если найду расхождения.",
            },
          },
        ],
      };
  }
  await released;
  return { text: "Ready." };
}
