// The desk: a master chain that suits small speakers.
/** Everything ends here: rumble out, a gentle glue, a soft ceiling below full scale. */
export function createMaster(context: BaseAudioContext): AudioNode {
  const rumble = context.createBiquadFilter();
  rumble.type = "highpass";
  rumble.frequency.value = 34;
  // A little frost on top; the harsh region below it is left alone.
  const air = context.createBiquadFilter();
  air.type = "highshelf";
  air.frequency.value = 6500;
  air.gain.value = 3.5;
  const glue = context.createDynamicsCompressor();
  glue.threshold.value = -15;
  glue.knee.value = 8;
  glue.ratio.value = 2.5;
  glue.attack.value = 0.012;
  glue.release.value = 0.16;
  const drive = context.createGain();
  drive.gain.value = 0.72;
  const ceiling = context.createWaveShaper();
  const KNEE = 0.55;
  const TOP = 0.84;
  ceiling.curve = Float32Array.from({ length: 2049 }, (_, i) => {
    const x = i / 1024 - 1;
    const size = Math.abs(x);
    if (size <= KNEE) return x;
    return Math.sign(x) * (KNEE + (TOP - KNEE) * Math.tanh((size - KNEE) / (TOP - KNEE)));
  });
  rumble.connect(air).connect(glue).connect(drive).connect(ceiling).connect(context.destination);
  return rumble;
}
