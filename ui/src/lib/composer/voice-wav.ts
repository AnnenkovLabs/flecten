import { t } from "../i18n.svelte";
/** Local models hear mono at 16 kHz; decoding for such a context resamples, without ffmpeg. */
export async function recordingSamples(recording: Blob): Promise<Float32Array> {
  const context = new OfflineAudioContext(1, 1, 16000);
  const audio = await context.decodeAudioData(await recording.arrayBuffer());
  if (audio.length === 0) throw new Error(t("The recording is empty."));
  return audio.getChannelData(0).subarray(0, 90 * 16000);
}

/** RMS of the loudest tenth of a second: how loud a recording got. */
export function loudest(samples: Float32Array): number {
  let loud = 0;
  for (let at = 0; at < samples.length; at += 1600) {
    const window = samples.subarray(at, at + 1600);
    let energy = 0;
    for (const sample of window) energy += sample * sample;
    loud = Math.max(loud, energy / window.length);
  }
  return Math.sqrt(loud);
}

const LONGEST = 15 * 16000;
const PAUSE = 16000 / 4;

/**
 * Where to split live speech that grew too long to recognize again and again: the quietest quarter
 * of a second in its second half. Undefined while it is still short.
 */
export function quietCut(samples: Float32Array): number | undefined {
  if (samples.length <= LONGEST) return undefined;
  let quietest = Number.POSITIVE_INFINITY;
  let cut = 0;
  for (let at = Math.floor(samples.length / 2); at + PAUSE <= samples.length; at += PAUSE) {
    let energy = 0;
    for (let index = at; index < at + PAUSE; index++) energy += (samples[index] ?? 0) ** 2;
    if (energy < quietest) {
      quietest = energy;
      cut = at + PAUSE / 2;
    }
  }
  return cut;
}

export function pcmWave(samples: Float32Array): Blob {
  const bytes = new ArrayBuffer(44 + samples.length * 2);
  const view = new DataView(bytes);
  const text = (offset: number, value: string) => {
    for (let index = 0; index < value.length; index++)
      view.setUint8(offset + index, value.charCodeAt(index));
  };
  text(0, "RIFF");
  view.setUint32(4, bytes.byteLength - 8, true);
  text(8, "WAVE");
  text(12, "fmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, 16000, true);
  view.setUint32(28, 32000, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  text(36, "data");
  view.setUint32(40, samples.length * 2, true);
  for (let index = 0; index < samples.length; index++) {
    const sample = Math.max(-1, Math.min(1, samples[index] ?? 0));
    view.setInt16(44 + index * 2, Math.round(sample * (sample < 0 ? 32768 : 32767)), true);
  }
  return new Blob([bytes], { type: "audio/wav" });
}
