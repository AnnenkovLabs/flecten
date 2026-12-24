/** Seconds between the audio clock and the ear: a headset's speakers are heard well after they are fed. */
export const latency = (context: BaseAudioContext): number =>
  Math.min(0.25, (context as Partial<AudioContext>).outputLatency || 0);
