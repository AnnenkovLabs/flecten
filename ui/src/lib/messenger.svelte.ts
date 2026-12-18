import { type AgentMessage, type ChatTarget, dialogue } from "../../../shared/subagents";
import { t } from "./i18n.svelte";
import type { SubagentView } from "./run/subagents.svelte";

export interface Draft {
  text: string;
  reply?: AgentMessage;
  sending?: boolean;
  failed?: boolean;
}

export class Messenger {
  selected = $state("team");
  drafts = $state<Record<string, Draft>>({});
}

type Person = AgentMessage["from"];
export function participantName(person: Person) {
  switch (person.id) {
    case "user":
      return t("You");
    case "team":
      return t("Team chat");
    case "parent":
      return t("Main agent");
    default:
      return person.name;
  }
}

export interface Room {
  key: string;
  target: ChatTarget;
  title: string;
  people: Person[];
  writable: boolean;
  messages: AgentMessage[];
}

export function chatDirectory(agents: readonly SubagentView[]): Room[] {
  const main = { id: "parent", name: t("Main agent") };
  const available = (agent: SubagentView) =>
    !agent.stopping && (agent.status === "running" || agent.status === "paused");
  const peers = agents.filter((agent) => available(agent) && agent.allowPeers);
  const rooms = new Map<string, Room>();
  const team: Room = {
    key: "team",
    title: t("Team chat"),
    target: { kind: "team" },
    people: [main, ...peers],
    writable: peers.length > 0,
    messages: [],
  };
  function pair(a: Person, b: Person, writable = false): Room {
    const key = JSON.stringify([a.id, b.id].sort());
    const existing = rooms.get(key);
    if (existing) return existing;
    const room: Room = {
      key,
      title: [a, b].map(participantName).join(" · "),
      writable,
      target: { kind: "direct", ids: [a.id, b.id] },
      people: [a, b],
      messages: [],
    };
    rooms.set(key, room);
    return room;
  }
  for (const agent of agents) pair(main, agent, available(agent));
  for (const [index, a] of peers.entries())
    for (const b of peers.slice(index + 1)) pair(a, b, true);

  const seen = new Set<string>();
  for (const agent of agents) {
    for (const message of agent.chat) {
      if (seen.has(message.id)) continue;
      seen.add(message.id);
      const members = dialogue(message);
      const room = members ? pair(...members) : team;
      room.messages.push(message);
    }
  }
  team.messages.sort((a, b) => a.sentAt - b.sentAt);
  const latest = (room: Room) => room.messages.at(-1)?.sentAt ?? 0;
  return [team, ...Array.from(rooms.values()).sort((a, b) => latest(b) - latest(a))];
}
