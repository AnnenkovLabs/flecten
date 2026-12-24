// The only sound of the night itself: a quiet wind that comes up when the room is gone.
export interface Wind {
  set(on: boolean): void;
}

export function createWind(out: AudioNode): Wind {
  const context = out.context;
  let level: GainNode | undefined;

  const build = (): GainNode => {
    // Brown noise, its ends crossfaded so the loop has no click.
    const buffer = context.createBuffer(1, Math.floor(context.sampleRate * 8), context.sampleRate);
    const data = buffer.getChannelData(0);
    let last = 0;
    for (let i = 0; i < data.length; i++) {
      last = (last + (Math.random() * 2 - 1) * 0.02) / 1.02;
      data[i] = last * 3.5;
    }
    const fade = Math.floor(context.sampleRate * 0.25);
    for (let i = 0; i < fade; i++)
      data[i] = data[i]! * (i / fade) + data[data.length - fade + i]! * (1 - i / fade);
    const source = context.createBufferSource();
    source.buffer = buffer;
    source.loop = true;
    const band = context.createBiquadFilter();
    band.type = "bandpass";
    band.frequency.value = 340;
    band.Q.value = 1.4;
    const sway = context.createOscillator();
    sway.frequency.value = 0.09;
    const depth = context.createGain();
    depth.gain.value = 130;
    sway.connect(depth).connect(band.frequency);
    const gain = context.createGain();
    gain.gain.value = 0;
    source.connect(band).connect(gain).connect(out);
    source.start();
    sway.start();
    return gain;
  };

  return {
    set(on) {
      if (!on && !level) return;
      level ??= build();
      level.gain.setTargetAtTime(on ? 0.16 : 0, context.currentTime, 0.2);
    },
  };
}
