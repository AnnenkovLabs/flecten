import type * as QuickJS from "quickjs-emscripten";
import type { FromWorker, ToWorker } from "./protocol";
import type { stackLine } from "./stack-line";

export interface WorkerBoot {
  port: MessagePort;
  wasm: ArrayBuffer;
  three: string;
  guest: string;
  pages: number;
  interruptMs: number;
  maxBytes: number;
  maxJson: number;
}

declare const QJS: typeof QuickJS;

// Runs in the sandboxed worker, shipped there with Function.prototype.toString() after the QuickJS bundle
// that defines the global QJS: reference nothing else outside its own body.
export function workerMain(readStack: typeof stackLine): void {
  self.onmessage = async ({ data }: MessageEvent<WorkerBoot>) => {
    const { port, wasm, three, guest, pages, interruptMs, maxBytes, maxJson } = data;
    const post = (message: FromWorker, transfer: Transferable[] = []) =>
      port.postMessage(message, transfer);
    let phase = "boot";
    const enter = (next: string) => {
      phase = next;
      post({ type: "phase", phase });
    };

    const describe = (error: any): string => {
      const message = String(error?.message ?? "");
      if (!error || message === "out of memory") {
        return `memory limit of ${pages / 16} MB exceeded in ${phase}${lineOf(error)}`;
      }
      if (message === "interrupted") {
        // The engine only knows where the enclosing function starts; 1:1 is the module itself.
        const at = readStack(String(error.stack));
        const where =
          at?.column && !(at.line === 1 && at.column === 1)
            ? `, in the function at line ${at.line}`
            : "";
        return `infinite loop or too much work in ${phase}${where}: stopped after ${interruptMs} ms`;
      }
      return `${error.name ?? "Error"}: ${message}${lineOf(error)}`;
    };
    const lineOf = (error: any) => {
      const at = readStack(String(error?.stack));
      return at ? ` (line ${at.line})` : "";
    };

    try {
      // Allocated at full size: quickjs-emscripten reads results through views cached in this buffer,
      // and growing the memory would detach them.
      const memory = new WebAssembly.Memory({ initial: pages, maximum: pages });
      const quickjs = await QJS.newQuickJSWASMModuleFromVariant(
        QJS.newVariant(QJS.RELEASE_SYNC, { wasmBinary: wasm, wasmMemory: memory }),
      );
      const runtime = quickjs.newRuntime();
      runtime.setMaxStackSize(512 * 1024);
      runtime.setModuleLoader((name) =>
        name === "three"
          ? three
          : { error: new Error(`import of "${name.slice(0, 60)}" is not allowed; only "three"`) },
      );
      const context = runtime.newContext();
      const deadline = () =>
        runtime.setInterruptHandler(QJS.shouldInterruptAfterDeadline(Date.now() + interruptMs));

      function fatal(handle: QuickJS.QuickJSHandle): never {
        throw new Error(describe(context.dump(handle)));
      }
      const flush = () => {
        const jobs = runtime.executePendingJobs();
        if (jobs.error) fatal(jobs.error);
      };
      const evaluate = (code: string, file: string) => {
        const result = context.evalCode(code, file, { type: "module" });
        if (result.error) return fatal(result.error);
        flush();
        return result.value;
      };

      evaluate(guest, "runtime.js");
      const stage = context.getProp(context.global, "__stage");
      context.setProp(context.global, "__stage", context.undefined);
      const methods = {
        start: context.getProp(stage, "start"),
        advance: context.getProp(stage, "advance"),
        frame: context.getProp(stage, "frame"),
      };
      /** The module's promise: pending while the author's top-level code is still telling. */
      let top: QuickJS.QuickJSHandle | undefined;

      const invoke = (name: keyof typeof methods, ...args: QuickJS.QuickJSHandle[]) => {
        const result = context.callFunction(methods[name], stage, ...args);
        for (const arg of args) arg.dispose();
        if (result.error) return fatal(result.error);
        return result.value;
      };

      const finished = (): boolean => {
        if (!top) return true;
        const state = context.getPromiseState(top);
        if (state.type === "rejected") fatal(state.error);
        if (state.type === "pending") return false;
        if (!state.notAPromise) state.value.dispose();
        top.dispose();
        top = undefined;
        return true;
      };

      const run = (time: number, input: string) => {
        const began = performance.now();
        deadline();
        invoke("advance", context.newNumber(time), context.newString(input)).dispose();
        flush();
        const done = finished();
        const value = invoke("frame");
        // Generated code shares this engine with the runtime, so whatever comes back is copied under hard caps.
        const text = context.getProp(value, 0);
        const json = context.getString(text);
        const list = context.getProp(value, 1);
        const length = context.getLength(list) ?? 0;
        if (json.length > maxJson || length > 1000) throw new Error("scene update is too large");
        const buffers: ArrayBuffer[] = [];
        let bytes = 0;
        for (let index = 0; index < length; index++) {
          const item = context.getProp(list, index);
          const view = context.getArrayBuffer(item);
          bytes += view.value.byteLength;
          if (bytes > maxBytes) throw new Error(`geometry over ${maxBytes} bytes in one update`);
          buffers.push(view.value.slice().buffer);
          view.dispose();
          item.dispose();
        }
        text.dispose();
        list.dispose();
        value.dispose();
        post({ type: "frame", ms: performance.now() - began, done, json, buffers }, buffers);
      };

      // A trap inside the WebAssembly module arrives as a host exception rather than a QuickJS error.
      const report = (error: unknown) => {
        const trap = error instanceof WebAssembly.RuntimeError || error instanceof RangeError;
        const text = error instanceof Error ? error.message : String(error);
        post({
          type: "error",
          error: trap ? `sandbox crashed in ${phase} (memory or stack limit): ${text}` : text,
        });
      };

      port.onmessage = ({ data: message }: MessageEvent<ToWorker>) => {
        try {
          if (message.type === "step") {
            phase = "the play";
            run(message.time, message.input);
            return;
          }
          enter("top level");
          deadline();
          invoke(
            "start",
            context.newNumber(message.time),
            context.newString(JSON.stringify(message.pictures)),
          ).dispose();
          top = evaluate(message.code, "scene.js");
          // A job that ran out of time rejects the module; report it under the right phase.
          finished();
          enter("the first onFrame");
          run(message.time, '{"selects":[],"said":[],"home":[]}');
        } catch (error) {
          report(error);
        }
      };
      post({ type: "booted" });
    } catch (error) {
      post({
        type: "error",
        error: `sandbox failed to start: ${error instanceof Error ? error.message : error}`,
      });
    }
  };
}
