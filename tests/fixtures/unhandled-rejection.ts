import { DiagnosticsRuntime } from "../../src/observability/runtime";

new DiagnosticsRuntime(process.cwd()).monitorRejections();
void Promise.reject(new Error("rejected operation sk-abcdefghijk"));
