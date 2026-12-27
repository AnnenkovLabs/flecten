import model from "../../../node_modules/@ricky0123/vad-web/dist/silero_vad_v5.onnx?url";
import worklet from "../../../node_modules/@ricky0123/vad-web/dist/vad.worklet.bundle.min.js?url&no-inline";
import wasm from "../../../node_modules/onnxruntime-web/dist/ort-wasm-simd-threaded.wasm?url";
import { FRAME } from "./turns";

/** Microphone frames with their speech probability. The audio thread resamples, a worker runs the model. */
export async function listen(
  context: AudioContext,
  stream: MediaStream,
  heard: (frame: Float32Array, probability: number) => void,
  failed: (error: string) => void,
): Promise<() => void> {
  await context.audioWorklet.addModule(worklet);
  const node = new AudioWorkletNode(context, "vad-helper-worklet", {
    processorOptions: { frameSamples: FRAME },
  });
  const worker = new Worker(new URL("./vad-worker.ts", import.meta.url), { type: "module" });
  const absolute = (url: string) => new URL(url, location.href).href;
  worker.postMessage({ model: absolute(model), wasm: absolute(wasm) });
  const waiting: Float32Array[] = [];
  const source = context.createMediaStreamSource(stream);
  const stop = () => {
    node.port.onmessage = null;
    source.disconnect();
    node.disconnect();
    worker.terminate();
  };
  // A model that did not load fails every frame from then on, so the first failure is the last.
  const broken = (error: string) => {
    stop();
    failed(error);
  };
  worker.onerror = (event) => broken(event.message);
  worker.onmessage = (event: MessageEvent<{ probability?: number; error?: string }>) => {
    if (event.data.error !== undefined) return broken(event.data.error);
    const frame = waiting.shift();
    if (frame) heard(frame, event.data.probability!);
  };
  node.port.onmessage = (event: MessageEvent<{ data?: ArrayBuffer }>) => {
    if (!event.data.data) return;
    const frame = new Float32Array(event.data.data);
    waiting.push(frame);
    worker.postMessage(frame);
  };
  const silence = context.createGain();
  silence.gain.value = 0;
  source.connect(node).connect(silence).connect(context.destination);
  return stop;
}
