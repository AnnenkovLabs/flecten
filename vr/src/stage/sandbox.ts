import wasmUrl from "../../../node_modules/@jitl/quickjs-wasmfile-release-sync/dist/emscripten-module.wasm?url";
import quickjs from "../../../node_modules/quickjs-emscripten/dist/index.global.js?raw";
import three from "../../../node_modules/three/build/three.core.js?raw";
import { guestRuntime } from "./guest";
import { guestMedia } from "./guest-media";
import { guestTime } from "./guest-time";
import { type FromWorker, INTERRUPT_MS, LIMITS, MEMORY_PAGES, type ToWorker } from "./protocol";
import { createSerializer } from "./serialize";
import { stackLine } from "./stack-line";
import { type WorkerBoot, workerMain } from "./worker";

export interface Frame {
  /** Opaque-origin iframe that owns the worker; removing it terminates the worker. */
  element: HTMLIFrameElement;
  port: MessagePort;
}

/** Starts `source` as a dedicated worker inside a locked-down iframe and hands it `boot` plus one end of a channel. */
export function openFrame(source: string, boot: object): Frame {
  const nonce = crypto.randomUUID();
  const element = document.createElement("iframe");
  element.setAttribute("sandbox", "allow-scripts");
  element.hidden = true;
  const policy = `default-src 'none'; script-src 'nonce-${nonce}' 'wasm-unsafe-eval'; worker-src blob:`;
  element.srcdoc = `<!doctype html><meta http-equiv="Content-Security-Policy" content="${policy}"><script nonce="${nonce}">
addEventListener("message", ({ data, source, ports }) => {
  if (source !== parent) return;
  const worker = new Worker(URL.createObjectURL(new Blob([data.source], { type: "text/javascript" })));
  worker.postMessage({ ...data.boot, port: ports[0] }, [ports[0]]);
}, { once: true });
</script>`;
  const { port1, port2 } = new MessageChannel();
  element.addEventListener(
    "load",
    () => element.contentWindow?.postMessage({ source, boot }, "*", [port2]),
    { once: true },
  );
  document.body.append(element);
  return { element, port: port1 };
}

let wasm: Promise<ArrayBuffer> | undefined;
const load = () => (wasm ??= fetch(wasmUrl).then((response) => response.arrayBuffer()));

export interface Sandbox {
  /** Set the receiver before sending; "booted" is replayed to a receiver that attaches late. */
  listen(receive: (message: FromWorker) => void): void;
  send(message: ToWorker): void;
  kill(): void;
}

export function createSandbox(): Sandbox {
  let receive: ((message: FromWorker) => void) | undefined;
  let frame: Frame | undefined;
  let early: FromWorker | undefined;
  let dead = false;
  const deliver = (message: FromWorker) => {
    if (receive) receive(message);
    else early = message;
  };

  load().then(
    (bytes) => {
      if (dead) return;
      const boot: Omit<WorkerBoot, "port"> = {
        wasm: bytes,
        three,
        guest: `import * as THREE from "three";\nglobalThis.__stage = (${guestRuntime})(THREE, { serializer: ${createSerializer}, time: ${guestTime}, media: ${guestMedia}, stackLine: ${stackLine} }, ${JSON.stringify(LIMITS)});`,
        pages: MEMORY_PAGES,
        interruptMs: INTERRUPT_MS,
        maxBytes: LIMITS.bytes,
        maxJson: LIMITS.json,
      };
      frame = openFrame(`${quickjs}\n;(${workerMain})(${stackLine});`, boot);
      frame.port.onmessage = ({ data }) => deliver(data as FromWorker);
    },
    (error) => {
      wasm = undefined;
      deliver({ type: "error", error: `sandbox failed to load: ${error}` });
    },
  );

  return {
    listen(next) {
      receive = next;
      if (early) next(early);
      early = undefined;
    },
    send: (message) => frame?.port.postMessage(message),
    kill() {
      dead = true;
      receive = undefined;
      frame?.port.close();
      frame?.element.remove();
    },
  };
}
