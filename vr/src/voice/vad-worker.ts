import * as ort from "onnxruntime-web/wasm";

// Silero v5: 512 new samples preceded by the last 64 of the previous frame, plus a carried state.
const scope = self as unknown as {
  postMessage(message: unknown): void;
  onmessage: ((event: MessageEvent) => void) | null;
};
let session: Promise<ort.InferenceSession> | undefined;
let state: ort.Tensor = new ort.Tensor("float32", new Float32Array(256), [2, 1, 128]);
const rate = new ort.Tensor("int64", BigInt64Array.from([16000n]));
const input = new Float32Array(576);
let chain: Promise<void> = Promise.resolve();

async function run(frame: Float32Array): Promise<void> {
  input.copyWithin(0, 512);
  input.set(frame, 64);
  const out = await (await session!).run({
    input: new ort.Tensor("float32", input, [1, 576]),
    state,
    sr: rate,
  });
  state = out.stateN as ort.Tensor;
  scope.postMessage({ probability: (out.output!.data as Float32Array)[0] });
}

scope.onmessage = (event) => {
  const data = event.data as { model: string; wasm: string } | Float32Array;
  if (data instanceof Float32Array) {
    chain = chain
      .then(() => run(data))
      .catch((error: unknown) => scope.postMessage({ error: String(error) }));
    return;
  }
  ort.env.wasm.wasmPaths = { wasm: data.wasm };
  ort.env.wasm.numThreads = 1;
  session = ort.InferenceSession.create(data.model);
  session.catch((error: unknown) => scope.postMessage({ error: String(error) }));
};
