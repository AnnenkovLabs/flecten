// Base64 must fit in the existing 4 MiB sidecar IPC envelope.
export const MAX_WAV_BYTES = 3 * 1024 * 1024 - 1024;

export function speechWav(wav: Buffer) {
  if (wav.length > MAX_WAV_BYTES)
    throw new Error("Synthesized speech exceeds the audio size limit.");
  if (wav.toString("ascii", 0, 4) !== "RIFF" || wav.toString("ascii", 8, 12) !== "WAVE")
    throw new Error("Speech synthesis did not return WAV audio.");
  let channels = 0;
  let sampleRate = 0;
  let samples: Buffer | undefined;
  for (let offset = 12; offset + 8 <= wav.length; ) {
    const type = wav.toString("ascii", offset, offset + 4);
    const size = wav.readUInt32LE(offset + 4);
    const start = offset + 8;
    const end = start + size;
    if (end > wav.length) break;
    if (
      type === "fmt " &&
      size >= 16 &&
      wav.readUInt16LE(start) === 1 &&
      wav.readUInt16LE(start + 14) === 16
    ) {
      channels = wav.readUInt16LE(start + 2);
      sampleRate = wav.readUInt32LE(start + 4);
    } else if (type === "data") {
      samples = wav.subarray(start, end);
    }
    offset = end + (size % 2);
  }
  if (!channels || !sampleRate || !samples?.length || samples.length % (channels * 2) !== 0)
    throw new Error("Speech synthesis did not return PCM16 WAV audio.");
  if (channels === 1) return { audio: wav.toString("base64"), sampleRate };

  const size = samples.length / channels;
  const mono = Buffer.alloc(44 + size);
  wav.copy(mono, 0, 0, 12);
  mono.writeUInt32LE(36 + size, 4);
  mono.write("fmt ", 12);
  mono.writeUInt32LE(16, 16);
  mono.writeUInt16LE(1, 20);
  mono.writeUInt16LE(1, 22);
  mono.writeUInt32LE(sampleRate, 24);
  mono.writeUInt32LE(sampleRate * 2, 28);
  mono.writeUInt16LE(2, 32);
  mono.writeUInt16LE(16, 34);
  mono.write("data", 36);
  mono.writeUInt32LE(size, 40);
  for (let offset = 0; offset < size; offset += 2) {
    let sum = 0;
    for (let channel = 0; channel < channels; channel++)
      sum += samples.readInt16LE(offset * channels + channel * 2);
    mono.writeInt16LE(Math.round(sum / channels), 44 + offset);
  }
  return { audio: mono.toString("base64"), sampleRate };
}
