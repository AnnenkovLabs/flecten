/** The teammate's voice: sentences are synthesised ahead and played without gaps, from its mouth. */
export interface Speaker {
  say(text: string, language: string, signal?: AbortSignal, written?: boolean): Promise<void>;
  hush(): void;
  duck(on: boolean): void;
  /** 0 to 1, for the mouth. */
  level(): number;
  place(x: number, y: number, z: number): void;
  readonly speaking: boolean;
}

export interface SpeakerHost {
  /** Audio of one sentence, or undefined when speech is not available. */
  synth(text: string, language: string, signal: AbortSignal): Promise<ArrayBuffer | undefined>;
  /** Shown instead of spoken. */
  caption(text: string): void;
}

interface Item {
  abort: AbortController;
  done(): void;
  source?: AudioBufferSourceNode;
}

/** A short decaying noise: the sound of a small wooden room. */
function room(context: AudioContext): AudioBuffer {
  const length = Math.floor(context.sampleRate * 0.25);
  const buffer = context.createBuffer(2, length, context.sampleRate);
  for (let channel = 0; channel < 2; channel++) {
    const data = buffer.getChannelData(channel);
    for (let i = 0; i < length; i++) data[i] = (Math.random() * 2 - 1) * (1 - i / length) ** 3;
  }
  return buffer;
}

export function createSpeaker(context: AudioContext, host: SpeakerHost): Speaker {
  const gain = context.createGain();
  const panner = new PannerNode(context, {
    panningModel: "HRTF",
    refDistance: 1.2,
    rolloffFactor: 0.6,
  });
  const wet = context.createGain();
  const convolver = context.createConvolver();
  const analyser = context.createAnalyser();
  const samples = new Float32Array(512);
  analyser.fftSize = samples.length;
  convolver.buffer = room(context);
  wet.gain.value = 0.08;
  gain.connect(panner).connect(context.destination);
  gain.connect(convolver).connect(wet).connect(panner);
  gain.connect(analyser);
  const items = new Set<Item>();
  let order: Promise<void> = Promise.resolve();
  let tail = 0;

  return {
    say(text, language, signal, written) {
      if (signal?.aborted) return Promise.resolve();
      return new Promise<void>((resolve) => {
        const abort = new AbortController();
        const item: Item = {
          abort,
          done() {
            if (!items.delete(item)) return;
            signal?.removeEventListener("abort", stop);
            resolve();
          },
        };
        const stop = () => {
          abort.abort();
          item.source?.stop();
          item.done();
        };
        items.add(item);
        signal?.addEventListener("abort", stop);
        // Requested now, played in turn.
        const audio = host
          .synth(text, language, abort.signal)
          .then((bytes) => (bytes ? context.decodeAudioData(bytes) : undefined))
          .catch(() => undefined);
        order = order.then(async () => {
          const buffer = await audio;
          if (abort.signal.aborted) return;
          if (!buffer) {
            if (!written) host.caption(text);
            setTimeout(item.done, Math.max(1500, text.length * 55));
            return;
          }
          const source = new AudioBufferSourceNode(context, { buffer });
          source.connect(gain);
          source.onended = item.done;
          tail = Math.max(tail, context.currentTime);
          source.start(tail);
          tail += buffer.duration;
          item.source = source;
        });
      });
    },
    hush() {
      for (const item of [...items]) {
        item.abort.abort();
        item.source?.stop();
        item.done();
      }
      tail = 0;
      gain.gain.value = 1;
    },
    duck(on) {
      gain.gain.setTargetAtTime(on ? 0.2 : 1, context.currentTime, 0.02);
    },
    level() {
      if (items.size === 0) return 0;
      analyser.getFloatTimeDomainData(samples);
      let sum = 0;
      for (const sample of samples) sum += sample * sample;
      return Math.min(1, Math.sqrt(sum / samples.length) * 6);
    },
    place(x, y, z) {
      panner.positionX.value = x;
      panner.positionY.value = y;
      panner.positionZ.value = z;
    },
    get speaking() {
      return items.size > 0;
    },
  };
}
