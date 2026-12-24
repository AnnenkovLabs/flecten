/** A wooden door's creak, made once. Knocks and clicks are the desk's own small sounds. */
export function createCreak(audio: AudioContext): () => void {
  let buffer: AudioBuffer | undefined;
  const make = (): AudioBuffer => {
    const rate = audio.sampleRate;
    const made = audio.createBuffer(1, Math.floor(rate * 0.55), rate);
    const data = made.getChannelData(0);
    let phase = 0;
    let ring = 0;
    let velocity = 0;
    for (let i = 0; i < data.length; i++) {
      const k = i / data.length;
      // Stick and slip: the clicks of the hinge come faster as the door gathers way.
      phase += (38 + 120 * Math.sin(k * Math.PI) ** 2) / rate;
      const kick = phase >= 1 ? 0.5 + Math.random() * 0.5 : 0;
      phase %= 1;
      // Each click rings the wood for a moment.
      velocity += kick * 0.16 - ring * ((Math.PI * 2 * 640) / rate) ** 2;
      velocity *= 0.985;
      ring += velocity;
      data[i] = ring * Math.sin(Math.PI * Math.min(1, k * 1.1)) * 0.5;
    }
    return made;
  };
  return () => {
    buffer ??= make();
    const source = audio.createBufferSource();
    const level = audio.createGain();
    level.gain.value = 0.35;
    source.buffer = buffer;
    source.connect(level).connect(audio.destination);
    source.start();
  };
}
