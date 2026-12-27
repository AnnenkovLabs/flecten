import type { Agent, AgentEvent, Games, Materials, Mood, Room, Stage, Voice } from "../contracts";
import { t } from "../text";
import { explain } from "./explain";

export interface Cast {
  agent: Agent;
  voice: Voice;
  room: Pick<Room, "mate" | "setState" | "ember" | "celebrate">;
  stage: Stage;
  games: Pick<Games, "signal" | "playing">;
  desk: { readonly menuOpen: boolean };
  materials(turn: string): { materials: Materials; description: string };
  language(): string;
  /** Is there a session with someone in it to show things to? */
  present(): boolean;
}

export interface Director {
  /** Puts away what is on the table. */
  clear(): void;
  /** The system menu is up or the headset is off: the round waits. */
  covered(on: boolean): void;
}

/** Turns what the agent does into what the room, the teammate, the round and the table show. */
export function createDirector({
  agent,
  voice,
  room,
  stage,
  games,
  desk,
  materials,
  language,
  present,
}: Cast): Director {
  const cards = new Set<string>();
  let phase: Extract<AgentEvent, { type: "phase" }>["phase"] = "idle";
  let listening = false;
  let showing: AbortController | undefined;
  /** From the first step until the table is cleared. */
  let onTable = false;
  let subagents: ReadonlyArray<{ id: string; name: string }> = [];
  let quiet: Array<() => void> = [];
  let hidden = false;
  const freeze = () => games.signal({ type: "freeze", frozen: hidden || cards.size > 0 });

  function mood(): Mood {
    if (listening) return "listening";
    if (cards.size) return "waiting";
    if (onTable) return "showing";
    if (phase === "working") return "working";
    return phase === "talking" ? "thinking" : "idle";
  }
  const settle = () => {
    room.mate.setMood(mood());
    room.setState({ working: phase === "working", subagents });
  };
  const clear = () => {
    showing?.abort();
    showing = undefined;
    onTable = false;
    stage.clear();
    settle();
  };
  const busy = () => voice.speaking || games.playing || desk.menuOpen;
  /** Resolves when the teammate has said everything it had to say the round is over and no menu is open. */
  const heard = () =>
    busy() ? new Promise<void>((resolve) => quiet.push(resolve)) : Promise.resolve();

  async function show(event: Extract<AgentEvent, { type: "answer" }>): Promise<void> {
    const { materials: things, description } = materials(event.turn);
    // Nothing real to point at means the words were enough.
    if (!description || !present()) return;
    showing?.abort();
    const own = new AbortController();
    showing = own;
    const work = {
      chat: event.chat,
      question: event.question,
      answer: event.text,
      description,
      materials: things,
      language: language(),
    };
    // The writing starts at once, but the first step waits until the answer has been heard and the table is free.
    const play: Stage["play"] = async (code, pictures, signal) => {
      await heard();
      if (own.signal.aborted) return { ok: true };
      const playing = stage.play(code, pictures, signal);
      onTable = true;
      settle();
      return playing;
    };
    try {
      await explain(agent, { play, clear: () => stage.clear() }, work, own.signal);
    } catch (error) {
      if (!own.signal.aborted) console.warn("Nothing was shown:", error);
    }
    if (showing !== own) return;
    onTable = stage.showing;
    settle();
  }

  agent.on((event) => {
    switch (event.type) {
      case "phase":
        // A new request starts with an empty table.
        if (phase === "idle" && event.phase !== "idle") clear();
        phase = event.phase;
        break;
      case "answer":
        void show(event);
        break;
      case "tests":
        games.signal(event);
        if (!event.passed) {
          room.ember();
          room.mate.play("wince");
        }
        // At the table the notebook says it; in a round nobody can read the notebook.
        else if (games.playing) void voice.say(t("The tests passed."), { language: language() });
        break;
      case "subagents":
        subagents = event.list;
        break;
      case "card":
        cards.add(event.card.id);
        freeze();
        break;
      case "card.closed":
        cards.delete(event.id);
        freeze();
        break;
      case "finished":
        games.signal(event);
        if (event.ok) {
          room.celebrate();
          room.mate.play("hop");
        }
        break;
      default:
        return;
    }
    settle();
  });

  voice.on((event) => {
    if (event.type === "level") {
      room.mate.hearing(event.person);
      room.mate.speaking(event.mate);
      if (busy() || !quiet.length) return;
      for (const resolve of quiet) resolve();
      quiet = [];
      return;
    }
    listening = event.type === "speech.started";
    if (event.type === "heard") room.mate.play("nod");
    settle();
  });

  return {
    clear,
    covered(on) {
      hidden = on;
      freeze();
    },
  };
}
