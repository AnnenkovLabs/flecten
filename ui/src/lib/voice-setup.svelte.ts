import { requestAgent } from "./desktop";
import { t } from "./i18n.svelte";
import type { AgentEvent } from "./types";
import type { VoiceSetup } from "./voice-settings";

type Response = Extract<AgentEvent, { type: "response" }>;
const SPEECH_TIMEOUT_MS = 16 * 60 * 1000;
const DOWNLOAD_TIMEOUT_MS = 6 * 60 * 60 * 1000;

/** Kept outside the settings panel: closing it must not lose a running download or its Cancel. */
export const voiceSetup = $state({
  setup: null as VoiceSetup | null,
  /** The prepare this window started; model "" is the engine alone. */
  job: null as { id: string; model: string; seen: boolean } | null,
  /** Where the last download was canceled: a model id, or "" for the engine. */
  paused: null as string | null,
  failure: null as { model: string; message: string } | null,
  checkFailure: "",
});

// Polls overlap, so an answer older than the one on screen is dropped.
let asked = 0;
let shown = 0;

function show(order: number, setup: VoiceSetup): void {
  if (order < shown) return;
  shown = order;
  if (voiceSetup.job && setup.download) voiceSetup.job.seen = true;
  voiceSetup.setup = setup;
  voiceSetup.checkFailure = "";
}

function finish(): void {
  voiceSetup.job = null;
  shown = ++asked;
  if (voiceSetup.setup) delete voiceSetup.setup.download;
}

const reason = (error: unknown, fallback: string): string =>
  error instanceof Error ? error.message : fallback;

export async function checkVoice(language: string): Promise<void> {
  const order = ++asked;
  try {
    const id = crypto.randomUUID();
    const response = await requestAgent<Response>({ type: "voice.check", id, language });
    if (!response.voiceSetup) throw new Error(t("Could not get the engine status."));
    show(order, response.voiceSetup);
  } catch (error) {
    if (order >= shown)
      voiceSetup.checkFailure = reason(error, t("Could not get the engine status."));
  }
}

export async function prepareVoice(language: string, model = ""): Promise<void> {
  if (voiceSetup.job) return;
  const id = crypto.randomUUID();
  voiceSetup.job = { id, model, seen: false };
  voiceSetup.paused = null;
  voiceSetup.failure = null;
  try {
    const response = await requestAgent<Response>(
      { type: "voice.prepare", id, language, ...(model ? { model } : {}) },
      DOWNLOAD_TIMEOUT_MS,
    );
    if (voiceSetup.job?.id !== id) return;
    if (!response.voiceSetup) throw new Error(t("Could not set up the local engine."));
    finish();
    show(++asked, response.voiceSetup);
  } catch (error) {
    if (voiceSetup.job?.id !== id) return;
    voiceSetup.failure = { model, message: reason(error, t("Could not set up the local engine.")) };
    finish();
  }
}

export function cancelVoice(): void {
  const job = voiceSetup.job;
  if (!job) return;
  void requestAgent({ type: "voice.cancel", id: job.id }).catch(() => undefined);
  voiceSetup.paused = job.model;
  finish();
}

/** Installs the engine of spoken answers; it has no steps to report, only an end. */
export const speechSetup = $state({ job: null as string | null, ready: false, failure: "" });

/** Whether the saved engine is already installed; without an answer the button offers to install. */
export async function checkSpeech(): Promise<void> {
  const response = await requestAgent<Response & { speech?: { engine: string; ready: boolean } }>({
    type: "voice.status",
  }).catch(() => undefined);
  if (!speechSetup.job && response?.speech?.engine === "supertonic")
    speechSetup.ready = response.speech.ready;
}

export async function prepareSpeech(): Promise<void> {
  if (speechSetup.job) return;
  const id = crypto.randomUUID();
  Object.assign(speechSetup, { job: id, ready: false, failure: "" });
  try {
    const response = await requestAgent<Response>(
      { type: "voice.speech.prepare", id },
      SPEECH_TIMEOUT_MS,
    );
    if (speechSetup.job !== id) return;
    speechSetup.ready = response.speechSetup?.ready ?? false;
    if (!speechSetup.ready)
      speechSetup.failure =
        response.speechSetup?.message ?? t("Could not set up the local engine.");
  } catch (error) {
    if (speechSetup.job !== id) return;
    speechSetup.failure = reason(error, t("Could not set up the local engine."));
  }
  speechSetup.job = null;
}

export function cancelSpeech(): void {
  if (!speechSetup.job) return;
  void requestAgent({ type: "voice.cancel", id: speechSetup.job }).catch(() => undefined);
  speechSetup.job = null;
}
