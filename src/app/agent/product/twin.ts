import { z } from "zod";
import dictionaryDescription from "../../../../prompts/agent-tools/dictionary_add.md" with {
  type: "text",
};
import forgetDescription from "../../../../prompts/agent-tools/twin_forget.md" with {
  type: "text",
};
import rulesDescription from "../../../../prompts/agent-tools/twin_list_rules.md" with {
  type: "text",
};
import teachDescription from "../../../../prompts/agent-tools/twin_teach.md" with { type: "text" };
import { isHuman } from "../../../../shared/actor";
import type { DictionarySnapshot } from "../../../../shared/dictionary";
import type { TwinSnapshot } from "../../../../shared/twin";
import type { Event } from "../../../core/types";
import { defineTool, type Tool } from "../../../tools/types";
import type { AgentHost } from "../host";
import { chatOf, ok, reads, reply, writes } from "./shared";

const ENTRY_LIMIT = 50;

/** What the person typed in this chat: nothing an agent, Twin or the harness wrote. */
function personWords(events: readonly Event[]) {
  return events.flatMap((event) => {
    if (event.type === "session.started")
      return !event.internal && !event.continuation && isHuman(event.actor) ? [event.prompt] : [];
    if (event.type === "steer.applied") return isHuman(event.actor) ? [event.text] : [];
    return [];
  });
}

export function twinTools(host: AgentHost): Tool[] {
  const twin = async (type: "twin.get" | "twin.teach" | "twin.forget", args = {}) =>
    (await reply<{ twin: TwinSnapshot }>(host, type, args)).twin;
  return [
    defineTool({
      ...reads,
      name: "twin_list_rules",
      description: rulesDescription.trim(),
      schema: z.strictObject({
        query: z.string().min(1).optional().describe("Only entries that mention this."),
      }),
      provenance: () => ({ source: "file", ref: "Twin library" }),
      async execute({ query }) {
        const { enabled, entries } = await twin("twin.get");
        const needle = query?.toLowerCase();
        const found = entries.filter(
          (entry) =>
            !needle ||
            `${entry.summary} ${entry.content} ${entry.appliesWhen}`.toLowerCase().includes(needle),
        );
        return ok(
          [
            `Twin is ${enabled ? "on" : "off"}. ${found.length} entries.`,
            ...found
              .slice(0, ENTRY_LIMIT)
              .map(
                (entry) =>
                  `- id: ${entry.id}, ${entry.layer}${entry.area ? `, ${entry.area.type}` : ""}: ${entry.summary}. Applies when: ${entry.appliesWhen}`,
              ),
            ...(found.length > ENTRY_LIMIT
              ? [`And ${found.length - ENTRY_LIMIT} more. Narrow with query.`]
              : []),
          ].join("\n"),
        );
      },
    }),
    defineTool({
      ...writes,
      name: "twin_teach",
      description: teachDescription.trim(),
      schema: z.strictObject({
        rule: z
          .string()
          .min(1)
          .max(2000)
          .describe("The user's own words, copied exactly from their message in this chat."),
        when: z.string().min(1).max(300).describe("The situation the rule applies to."),
      }),
      risk: ({ rule, when }) => ({
        label: "Teach Twin a rule",
        detail: `Saved to the Twin library for every project: "${rule}". Applies when: ${when}`,
      }),
      async execute({ rule, when }, context) {
        const { events } = await reply<{ events: Event[] }>(host, "sessions.get", {
          id: chatOf(context),
        });
        // Twin learns only from the person: a rule they did not say would put words in their mouth.
        if (!personWords(events).some((words) => words.includes(rule)))
          throw new Error(
            "rule must be an exact quote from a message the user typed in this chat. Copy their words.",
          );
        const { enabled } = await twin("twin.teach", {
          summary: rule.slice(0, 300),
          content: rule,
          appliesWhen: when,
        });
        return ok(
          `Twin saved the rule.${enabled ? "" : " Twin is off in this project, so it does not act on it until the user switches it on."}`,
        );
      },
    }),
    defineTool({
      ...writes,
      name: "twin_forget",
      description: forgetDescription.trim(),
      schema: z.strictObject({ id: z.string().min(1).describe("Entry id from twin_list_rules.") }),
      risk: ({ id }) => ({
        label: "Forget what Twin learned",
        detail: `Entry ${id} is removed from the Twin library for every project.`,
      }),
      async execute({ id }) {
        const entry = (await twin("twin.get")).entries.find((item) => item.id === id);
        if (!entry)
          throw new Error("Twin has no entry with that id. Call twin_list_rules for the ids.");
        await twin("twin.forget", { id, expectedRevision: entry.revision });
        return ok(`Twin forgot: ${entry.summary}`);
      },
    }),
    defineTool({
      ...writes,
      name: "dictionary_add",
      description: dictionaryDescription.trim(),
      schema: z.strictObject({
        term: z.string().trim().min(1).max(160),
        meaning: z.string().trim().min(1).max(4000),
      }),
      async execute({ term, meaning }) {
        const { dictionary } = await reply<{ dictionary: DictionarySnapshot }>(
          host,
          "dictionary.list",
        );
        const old = dictionary.entries.find(
          (entry) => entry.source === "local" && entry.term === term,
        );
        const { source: _source, revision, ...kept } = old ?? {};
        await host.command("dictionary.save", {
          entry: {
            id: `term-${crypto.randomUUID()}`,
            category: "general",
            ...kept,
            term,
            definition: meaning,
          },
          expectedRevision: revision ?? 0,
        });
        return ok(`${old ? "Updated" : "Added"} "${term}" in the project's local dictionary.`);
      },
    }),
  ];
}
