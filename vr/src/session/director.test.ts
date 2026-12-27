import { expect, test } from "bun:test";
import type { AgentEvent, VoiceEvent } from "../contracts";
import { type Cast, createDirector } from "./director";

function cast(description = "## Pictures\n- after.png: the page") {
  const log: string[] = [];
  let agentListener: (event: AgentEvent) => void = () => {};
  let voiceListener: (event: VoiceEvent) => void = () => {};
  const results = [{ ok: false as const, error: "line 3" }, { ok: true as const }];
  const everything = {
    agent: {
      on: (listener: typeof agentListener) => {
        agentListener = listener;
        return () => {};
      },
      command: async (type: string, fields: { previous?: { error: string } }) => {
        log.push(`${type} ${fields.previous?.error ?? "first"}`);
        return { scene: { code: "step()" } };
      },
    },
    voice: {
      on: (listener: typeof voiceListener) => {
        voiceListener = listener;
        return () => {};
      },
      say: async (text: string) => void log.push(`say ${text}`),
      speaking: false,
    },
    room: {
      mate: {
        setMood: (mood: string) => log.push(`mood ${mood}`),
        play() {},
        hearing() {},
        speaking() {},
      },
      setState() {},
      ember() {},
      celebrate() {},
    },
    stage: {
      showing: false,
      play: async () => (log.push("play"), results.shift()!),
      clear: () => log.push("clear"),
    },
    games: {
      playing: false,
      signal: (event: { type: string; frozen?: boolean }) =>
        log.push(`game ${event.type} ${event.frozen ?? ""}`),
    },
    desk: { menuOpen: false },
    materials: () => ({ materials: { pictures: {} }, description }),
    language: () => "en",
    present: () => true,
  } as unknown as Cast;
  const director = createDirector(everything);
  return {
    director,
    log,
    agent: (event: AgentEvent) => agentListener(event),
    voice: (event: VoiceEvent) => voiceListener(event),
    mouth: everything.voice as { speaking: boolean },
    desk: everything.desk as { menuOpen: boolean },
  };
}
const rest = () => new Promise((resolve) => setTimeout(resolve, 5));

test("a failed scene is repaired once with its error", async () => {
  const { log, agent } = cast();
  agent({ type: "answer", chat: "s_1", turn: "1", question: "q", text: "a" });
  await rest();
  expect(log.filter((line) => line.startsWith("vr.scene") || line === "play")).toEqual([
    "vr.scene first",
    "play",
    "vr.scene line 3",
    "play",
  ]);
});

test("nothing is requested when there is nothing real to show", async () => {
  const { log, agent } = cast("");
  agent({ type: "answer", chat: "s_1", turn: "1", question: "q", text: "a" });
  await rest();
  expect(log.some((line) => line.startsWith("vr.scene"))).toBe(false);
});

test("the table waits until the answer has been heard", async () => {
  const { log, agent, voice, mouth } = cast();
  mouth.speaking = true;
  agent({ type: "answer", chat: "s_1", turn: "1", question: "q", text: "a" });
  await rest();
  expect(log).not.toContain("play");
  mouth.speaking = false;
  voice({ type: "level", person: 0, mate: 0 });
  await rest();
  expect(log).toContain("play");
});

test("nothing is shown behind an open menu", async () => {
  const { log, agent, voice, desk } = cast();
  desk.menuOpen = true;
  agent({ type: "answer", chat: "s_1", turn: "1", question: "q", text: "a" });
  await rest();
  voice({ type: "level", person: 0, mate: 0 });
  await rest();
  expect(log).not.toContain("play");
  desk.menuOpen = false;
  voice({ type: "level", person: 0, mate: 0 });
  await rest();
  expect(log).toContain("play");
});

test("a round stays frozen until the last card is answered", () => {
  const { log, agent } = cast();
  const card = { kind: "approval" as const, title: "Delete the folder", choices: [] };
  agent({ type: "card", card: { ...card, id: "a" } });
  agent({ type: "card", card: { ...card, id: "b" } });
  agent({ type: "card.closed", id: "a" });
  expect(log).not.toContain("game freeze false");
  agent({ type: "card.closed", id: "b" });
  expect(log).toContain("game freeze false");
});

test("the teammate steps aside before the first thing stands on the table", async () => {
  const { log, agent } = cast();
  agent({ type: "answer", chat: "s_1", turn: "1", question: "q", text: "a" });
  await rest();
  expect(log[log.indexOf("play") + 1]).toBe("mood showing");
  expect(log.at(-1)).toBe("mood idle");
});

test("answering a card does not restart a round nobody can see", () => {
  const { log, agent, director } = cast();
  director.covered(true);
  agent({ type: "card", card: { id: "a", kind: "approval", title: "t", choices: [] } });
  agent({ type: "card.closed", id: "a" });
  expect(log.filter((line) => line.startsWith("game freeze")).at(-1)).toBe("game freeze true");
  director.covered(false);
  expect(log.at(-1)).toBe("game freeze false");
});
