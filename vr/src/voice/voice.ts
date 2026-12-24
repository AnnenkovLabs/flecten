import { type Object3D, Quaternion, Vector3 } from "three";
import { z } from "zod";
import type { VrAgent } from "../client/types";
import type { Voice, VoiceEvent } from "../contracts";
import { t } from "../text";
import { listen } from "./listen";
import { createSpeaker, type Speaker } from "./speak";
import { createTerms } from "./terms";
import { createTurns } from "./turns";
import { fromBase64, toWav } from "./wav";

const Spoken = z.object({ speech: z.object({ audio: z.string() }) });
const Heard = z.object({ text: z.string(), language: z.string().optional() });

export interface VoiceOptions {
  /** Where the teammate's voice comes from and who hears it. */
  mouth: Object3D;
  head: Object3D;
  /** Sentences to show on paper when they cannot be spoken. */
  caption(text: string): void;
}

export interface VrVoice extends Voice {
  winded(seconds: number): void;
}

export function createVoice(agent: VrAgent, options: VoiceOptions): VrVoice {
  const listeners = new Set<(event: VoiceEvent) => void>();
  const emit = (event: VoiceEvent) => {
    for (const listener of listeners) listener(event);
  };
  const terms = createTerms(agent);
  const level = { type: "level" as const, person: 0, mate: 0 };
  const position = new Vector3();
  const forward = new Vector3();
  const up = new Vector3();
  const turn = new Quaternion();
  let context: AudioContext | undefined;
  let speaker: Speaker | undefined;
  let heardLanguage: string | undefined;
  let muted = false;
  let told = false;
  let talking = "";
  let interrupted = "";
  let transcribing: Promise<void> = Promise.resolve();

  const turns = createTurns((event) => {
    if (event.type === "started") {
      speaker?.duck(true);
      emit({ type: "speech.started" });
    } else if (event.type === "confirmed") {
      // The rest of the interrupted answer stays unspoken.
      if (speaker?.speaking) interrupted = talking;
      speaker?.hush();
    } else {
      speaker?.duck(false);
      level.person = 0;
      emit({ type: "speech.ended" });
      if (event.type === "ended") transcribing = transcribing.then(() => transcribe(event.audio));
    }
  });

  async function transcribe(audio: Float32Array): Promise<void> {
    try {
      const reply = await agent.command("voice.transcribe", {
        id: crypto.randomUUID(),
        audio: toWav(audio),
        mimeType: "audio/wav",
        terms: terms.list(),
        live: true,
      });
      const { text, language } = Heard.parse(reply);
      if (!text.trim()) return;
      heardLanguage = language ?? heardLanguage;
      emit({ type: "heard", text: text.trim(), ...(language ? { language } : {}) });
    } catch {
      emit({ type: "failed", error: t("I did not catch that.") });
    }
  }

  async function synth(
    text: string,
    language: string,
    signal: AbortSignal,
  ): Promise<ArrayBuffer | undefined> {
    const id = crypto.randomUUID();
    const cancel = () => void agent.command("voice.cancel", { id }).catch(() => {});
    signal.addEventListener("abort", cancel);
    try {
      return fromBase64(
        Spoken.parse(await agent.command("voice.speak", { id, text, language }, signal)).speech
          .audio,
      );
    } catch {
      if (!signal.aborted && !told) {
        told = true;
        options.caption(
          t("Speech is not set up. Turn on voice in Flecten settings on your computer."),
        );
      }
      return undefined;
    } finally {
      signal.removeEventListener("abort", cancel);
    }
  }

  async function prepare(): Promise<void> {
    await Promise.allSettled([terms.refresh(), agent.command("voice.warm")]);
  }

  const say: Voice["say"] = (text, how) => {
    const language = (how?.language ?? heardLanguage ?? navigator.language).split("-")[0]!;
    if (speaker) return speaker.say(text, language, how?.signal, how?.written);
    if (!how?.written) options.caption(text);
    return Promise.resolve();
  };

  agent.on((event) => {
    if (event.type === "connection" && event.state === "online") void prepare();
    if (event.type !== "sentence" || event.turn === interrupted) return;
    talking = event.turn;
    void say(event.text);
  });

  return {
    async start(audio, stream) {
      context = audio;
      speaker = createSpeaker(audio, { synth, caption: options.caption });
      void prepare();
      if (!stream)
        return emit({ type: "failed", error: t("I cannot hear you. Allow the microphone.") });
      await listen(
        audio,
        stream,
        (frame, probability) => {
          if (muted) return;
          let sum = 0;
          for (const sample of frame) sum += sample * sample;
          level.person = Math.min(1, Math.sqrt(sum / frame.length) * 8);
          turns.push(frame, probability, speaker?.speaking === true);
        },
        (error) => emit({ type: "failed", error }),
      );
    },
    say,
    hush: () => speaker?.hush(),
    mute(next) {
      muted = next;
      if (next) turns.reset();
    },
    on(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    get speaking() {
      return speaker?.speaking === true;
    },
    winded: (seconds) => turns.winded(seconds),
    update() {
      if (!context || !speaker) return;
      options.mouth.getWorldPosition(position);
      speaker.place(position.x, position.y, position.z);
      const listener = context.listener;
      options.head.getWorldPosition(position);
      options.head.getWorldQuaternion(turn);
      forward.set(0, 0, -1).applyQuaternion(turn);
      up.set(0, 1, 0).applyQuaternion(turn);
      listener.positionX.value = position.x;
      listener.positionY.value = position.y;
      listener.positionZ.value = position.z;
      listener.forwardX.value = forward.x;
      listener.forwardY.value = forward.y;
      listener.forwardZ.value = forward.z;
      listener.upX.value = up.x;
      listener.upY.value = up.y;
      listener.upZ.value = up.z;
      level.mate = speaker.level();
      emit(level);
    },
  };
}
