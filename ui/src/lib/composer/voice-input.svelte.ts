import { requestAgent } from "../desktop";
import { t } from "../i18n.svelte";
import { toast } from "../toast.svelte";
import type { AgentEvent } from "../types";
import type { VoiceState } from "../voice";
import { encodeRecording, VoiceRecorder } from "./voice-recorder";
import { pcmWave, quietCut, recordingSamples } from "./voice-wav";

export interface VoiceTarget {
  /** Puts the words where the caret is. */
  insert(transcript: string): void;
}
type Response = Extract<AgentEvent, { type: "response" }>;

const LIVE_PAUSE_MS = 400;
/** Less than this holds no word yet. */
const LIVE_SAMPLES = 16000 / 2;

/** One dictation belongs to one draft. It never sends a message itself. */
export class VoiceInput {
  state = $state<VoiceState>("idle");
  stream = $state.raw<MediaStream | null>(null);
  elapsed = $state(0);
  provider = $state("");
  /** The words heard so far, shown at the caret until the final text replaces them. */
  live = $state("");
  readonly supported =
    typeof navigator !== "undefined" &&
    !!navigator.mediaDevices?.getUserMedia &&
    typeof MediaRecorder !== "undefined";
  #recorder: VoiceRecorder | null = null;
  #id: string | null = null;
  #timer: ReturnType<typeof setInterval> | undefined;
  #destination: Response["voice"] = undefined;
  #following: Promise<void> | undefined;
  readonly #target: VoiceTarget;

  constructor(target: VoiceTarget) {
    this.#target = target;
  }

  get active(): boolean {
    return this.state === "requesting" || this.state === "listening" || this.state === "processing";
  }

  get status(): string {
    if (this.state === "requesting") return t("Connecting to microphone…");
    if (this.state === "processing") return t("Transcribing…");
    const seconds = Math.floor(this.elapsed / 1000);
    return t("Recording {0}:{1}", [
      Math.floor(seconds / 60),
      String(seconds % 60).padStart(2, "0"),
    ]);
  }

  async start(): Promise<void> {
    if (!this.supported || this.active) return;
    const id = crypto.randomUUID();
    this.#id = id;
    this.state = "requesting";
    this.elapsed = 0;
    this.provider = "";
    try {
      const response = await requestAgent<Response>({ type: "voice.status" });
      if (this.#id !== id) return;
      if (!response.voice) throw new Error(t("Couldn't load voice input settings."));
      this.provider = response.voice.provider;
      this.#destination = response.voice;
      const recorder = new VoiceRecorder();
      this.#recorder = recorder;
      const stream = await recorder.start(
        () => void this.stop(),
        (error) => this.#fail(id, error),
      );
      if (this.#id !== id) {
        recorder.cancel();
        return;
      }
      this.stream = stream;
      this.state = "listening";
      const started = performance.now();
      this.#timer = setInterval(() => {
        this.elapsed = performance.now() - started;
      }, 250);
      // Live words are an extra: when they fail, the final text still comes or says why.
      this.#following = this.#destination.live
        ? this.#follow(id, recorder).catch(() => undefined)
        : undefined;
    } catch (error) {
      this.#fail(id, error);
    }
  }

  /** Recognizes the last seconds again and again while the user talks. */
  async #follow(id: string, recorder: VoiceRecorder): Promise<void> {
    const listening = () => this.#id === id && this.state === "listening";
    let settled = "";
    let from = 0;
    let took = 0;
    while (listening()) {
      // A busy processor rests as long as it worked.
      await new Promise((resolve) => setTimeout(resolve, Math.max(LIVE_PAUSE_MS, took)));
      const recorded = recorder.recorded();
      if (!listening() || recorded.size === 0) continue;
      // The first pieces of a recording may not decode yet.
      const samples = (await recordingSamples(recorded).catch(() => undefined))?.subarray(from);
      if (!listening() || !samples || samples.length < LIVE_SAMPLES) continue;
      const cut = quietCut(samples);
      const started = performance.now();
      const words = await this.#transcribe(id, pcmWave(samples.subarray(0, cut)), true);
      if (this.#id !== id) return;
      took = performance.now() - started;
      const heard = [settled, words.trim()].filter(Boolean).join(" ");
      if (cut === undefined) this.live = heard;
      else {
        settled = heard;
        from += cut;
      }
    }
  }

  async #transcribe(id: string, recording: Blob, live = false): Promise<string> {
    const destination = this.#destination;
    const audio = await encodeRecording(recording);
    const response = await requestAgent<Response>(
      {
        type: "voice.transcribe",
        id,
        audio,
        mimeType: recording.type,
        ...(live ? { live } : {}),
        ...(destination ? { destination } : {}),
      },
      destination?.engine === "local" ? 305_000 : 65_000,
    );
    if (typeof response.text !== "string") throw new Error(t("The service returned invalid text."));
    return response.text;
  }

  async stop(): Promise<void> {
    if (this.state !== "listening" || !this.#recorder || !this.#id) return;
    const id = this.#id;
    this.state = "processing";
    clearInterval(this.#timer);
    this.stream = null;
    try {
      let recording = await this.#recorder.stop();
      if (this.#id !== id) return;
      if (this.#destination?.engine === "local") {
        recording = pcmWave(await recordingSamples(recording));
        // The model answers one request at a time.
        await this.#following;
      }
      if (this.#id !== id) return;
      const text = await this.#transcribe(id, recording);
      if (this.#id !== id) return;
      if (!text.trim()) throw new Error(t("Speech wasn't recognized. Try again."));
      this.live = "";
      this.#target.insert(text);
      this.#id = null;
      this.#destination = undefined;
      this.#following = undefined;
      this.#recorder = null;
      this.state = "idle";
    } catch (error) {
      this.#fail(id, error);
    }
  }

  cancel(): void {
    const id = this.#id;
    const asked = this.state === "processing" || this.#following !== undefined;
    this.#id = null;
    this.#destination = undefined;
    this.#following = undefined;
    this.live = "";
    this.#recorder?.cancel();
    this.#recorder = null;
    clearInterval(this.#timer);
    this.stream = null;
    this.state = "idle";
    if (id && asked) void requestAgent({ type: "voice.cancel", id }).catch(() => undefined);
  }

  dispose(): void {
    this.cancel();
  }

  #fail(id: string, error: unknown): void {
    if (this.#id !== id) return;
    this.cancel();
    this.state = "error";
    const denied =
      error instanceof DOMException &&
      (error.name === "NotAllowedError" || error.name === "SecurityError");
    toast.error(
      denied
        ? t("Microphone access is blocked. Allow it in system settings.")
        : error instanceof Error
          ? error.message
          : t("Couldn't record speech."),
    );
  }
}
