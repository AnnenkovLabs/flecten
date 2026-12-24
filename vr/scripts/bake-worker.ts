import { type Job, trace } from "./bake-trace";

self.onmessage = (event: MessageEvent<Job>) => postMessage(trace(event.data));
