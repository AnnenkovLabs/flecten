import { required } from "./server-input";
import type { Handler } from "./server-session-handlers";
import type { AppService } from "./service";

export const VOICE_COMMANDS = [
  "voice.cancel",
  "voice.check",
  "voice.prepare",
  "voice.speak",
  "voice.speech.prepare",
  "voice.status",
  "voice.transcribe",
  "voice.warm",
  "vr.cancel",
  "vr.scene",
] as const;
export type VoiceCommandType = (typeof VOICE_COMMANDS)[number];

/** Dictation, speech and the scenes a headset asks for. */
export function voiceHandlers(app: AppService): Record<VoiceCommandType, Handler> {
  return {
    "voice.status": async () => {
      const [voice, speech] = await Promise.all([app.voice.status(), app.voice.speechStatus()]);
      return { voice, speech };
    },
    "voice.speak": async (command) => ({ speech: await app.voice.speak(command) }),
    "voice.speech.prepare": async (command) => ({
      speechSetup: await app.voice.prepareSpeech(command),
    }),
    "voice.warm": () => {
      app.voice.warm();
      return {};
    },
    "vr.scene": async (command) => ({ scene: await app.vr.scene(command) }),
    "vr.cancel": (command) => {
      app.vr.cancel(command.id);
      return {};
    },
    "voice.check": async (command) => ({ voiceSetup: await app.voice.setup(command, false) }),
    "voice.prepare": async (command) => ({ voiceSetup: await app.voice.setup(command, true) }),
    "voice.transcribe": async (command) => ({ text: await app.voice.transcribe(command) }),
    "voice.cancel": (command) => {
      app.voice.cancel(required(command, "id"));
      return {};
    },
  };
}
