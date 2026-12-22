import type { RemotePairing, RemoteSettingsPatch, RemoteState } from "../../../shared/remote";
import type { MessageKey } from "./i18n/catalogs";
import type { AgentCommand, AgentEvent } from "./types";

let fallbackBridge: DesktopBridge | undefined;
let t: (key: MessageKey) => string;

export function initializeDesktop(translate: typeof t, fallback?: DesktopBridge): void {
  t = translate;
  fallbackBridge = fallback;
}

export function getDesktop(): DesktopBridge | undefined {
  return typeof window !== "undefined" ? (window.desktop ?? fallbackBridge) : undefined;
}

export const MAX_PROMPT_CHARS = 200_000;

export type UpdaterState =
  | "idle"
  | "checking"
  | "available"
  | "downloading"
  | "downloaded"
  | "error";

export interface UpdaterStatus {
  state: UpdaterState;
  enabled: boolean;
  version?: string;
  percent?: number;
  message?: string;
}

export interface PickedFile {
  path: string;
  name: string;
  size: number;
  kind: string;
}

export interface LoadedImage {
  dataUrl: string;
  mime: string;
  size: number;
}

export interface DesktopBridge {
  setLocale?: (locale: string) => void;
  setInterfaceScale?: (percentage: number) => void;
  remote?: {
    state(): Promise<RemoteState>;
    change(patch: RemoteSettingsPatch): Promise<RemoteState>;
    pair(): Promise<RemotePairing>;
    revoke(deviceId: string): Promise<RemoteState>;
    testPush(): Promise<{ sent: number }>;
    onState(listener: (state: RemoteState) => void): () => void;
  };
  control?(action: "minimize" | "maximize" | "close"): void;
  restartHost?: () => Promise<"restarted" | "busy" | "failed">;
  chooseProject?: () => Promise<string | null>;
  pickModule?: () => Promise<string | null>;
  selectProject?: (path: string | null, sessionId?: string) => Promise<string>;
  selectServerProject?: (path: string, sessionId?: string) => Promise<string>;
  removeProject?: (path: string) => Promise<void>;
  revealPath?: (path: string) => Promise<void>;
  pickAttachments?: () => Promise<PickedFile[]>;
  pasteImage?: () => Promise<PickedFile | null>;
  describePaths?: (paths: string[]) => Promise<PickedFile[]>;
  uploadFiles?: (files: readonly File[]) => Promise<PickedFile[]>;
  readImage?: (path: string) => Promise<LoadedImage | null>;
  saveEditedImage?: (dataUrl: string, baseName?: string) => Promise<PickedFile | null>;
  pathForFile?: (file: File) => string;
  findInPage?: (text: string) => Promise<number>;
  openExternal?: (url: string) => Promise<void>;
  agent?: {
    send(command: AgentCommand): unknown;
    onEvent(listener: (event: AgentEvent) => void): () => void;
  };
  updater?: {
    state(): Promise<UpdaterStatus>;
    check(): Promise<UpdaterStatus>;
    download(): Promise<UpdaterStatus>;
    install(): Promise<UpdaterStatus>;
    onStatus(listener: (status: UpdaterStatus) => void): () => void;
  };
}

declare global {
  interface Window {
    desktop?: DesktopBridge;
  }
}

type DistributiveOmit<T, K extends PropertyKey> = T extends unknown ? Omit<T, K> : never;
type RequestCommand = DistributiveOmit<Extract<AgentCommand, { requestId: string }>, "requestId">;

export function controlWindow(action: "minimize" | "maximize" | "close"): void {
  getDesktop()?.control?.(action);
}

export function canRestartHost(): boolean {
  return typeof window !== "undefined" && typeof getDesktop()?.restartHost === "function";
}

export async function restartHost() {
  try {
    return (await getDesktop()?.restartHost?.()) ?? "failed";
  } catch {
    return "failed";
  }
}

export async function chooseProject(): Promise<string | null> {
  return (await getDesktop()?.chooseProject?.()) ?? null;
}

export async function pickModule(): Promise<string | null> {
  return (await getDesktop()?.pickModule?.()) ?? null;
}

export async function revealPath(path: string): Promise<void> {
  const desktop = getDesktop();
  if (!desktop?.revealPath) {
    throw new Error(t("Folder selection is available in the app"));
  }
  await desktop.revealPath(path);
}

/** Explicit OAuth/elicitation consent is the only caller. The shell validates http(s). */
export async function openExternal(url: string): Promise<void> {
  const desktop = getDesktop();
  if (!desktop?.openExternal)
    throw new Error(t("Opening a browser is available in the desktop app"));
  await desktop.openExternal(url);
}

export async function pickAttachments(): Promise<PickedFile[]> {
  return (await getDesktop()?.pickAttachments?.()) ?? [];
}

export async function pasteImage(): Promise<PickedFile | null> {
  return (await getDesktop()?.pasteImage?.()) ?? null;
}

export async function readImage(path: string): Promise<LoadedImage | null> {
  return (await getDesktop()?.readImage?.(path)) ?? null;
}

export async function saveEditedImage(
  dataUrl: string,
  baseName?: string,
): Promise<PickedFile | null> {
  return (await getDesktop()?.saveEditedImage?.(dataUrl, baseName)) ?? null;
}

/** Highlights matches in the thread with Chromium find-in-page. Returns null outside Electron. */
export async function findInThread(text: string): Promise<number | null> {
  const find = getDesktop()?.findInPage;
  return find ? find(text) : null;
}

/** Real paths for dropped or pasted files. Electron 32+ removed File.path, so the bridge asks webUtils. */
export async function describeDroppedFiles(files: readonly File[]): Promise<{
  accepted: PickedFile[];
  missing: number;
}> {
  const bridge = getDesktop();
  if (bridge?.uploadFiles) return { accepted: await bridge.uploadFiles(files), missing: 0 };
  const paths = files.map((file) => bridge?.pathForFile?.(file) ?? "").filter(Boolean);
  const accepted = paths.length > 0 ? ((await bridge?.describePaths?.(paths)) ?? []) : [];
  return { accepted, missing: files.length - accepted.length };
}

interface AgentGate {
  readonly blocked: boolean;
  readonly disconnected: boolean;
}

let gate: AgentGate | undefined;

/** The renderer supplies its live state. Importing the transport must not initialize any stores. */
export function bindAgentGate(state: AgentGate): () => void {
  gate = state;
  return () => {
    if (gate === state) gate = undefined;
  };
}

export function sendAgent(command: AgentCommand): boolean {
  if (gate?.blocked && command.type !== "hello" && (command.type !== "stop" || gate.disconnected))
    return false;
  const bridge = getDesktop()?.agent;
  if (!bridge) return false;
  if (
    "prompt" in command &&
    typeof command.prompt === "string" &&
    command.prompt.length > MAX_PROMPT_CHARS
  ) {
    return false;
  }
  // The sidecar speaks JSONL; detach reactive proxies before Electron clones the command.
  return bridge.send(JSON.parse(JSON.stringify(command)) as AgentCommand) !== false;
}

export function onAgentEvent(listener: (event: AgentEvent) => void): () => void {
  const unsubscribe = getDesktop()?.agent?.onEvent(listener);
  return typeof unsubscribe === "function" ? unsubscribe : () => undefined;
}

export async function getUpdaterState(): Promise<UpdaterStatus | null> {
  return (await getDesktop()?.updater?.state()) ?? null;
}

export async function checkUpdate(): Promise<UpdaterStatus | null> {
  return (await getDesktop()?.updater?.check()) ?? null;
}

export async function downloadUpdate(): Promise<UpdaterStatus | null> {
  return (await getDesktop()?.updater?.download()) ?? null;
}

export async function installUpdate(): Promise<UpdaterStatus | null> {
  return (await getDesktop()?.updater?.install()) ?? null;
}

export function onUpdaterStatus(listener: (status: UpdaterStatus) => void): () => void {
  const unsubscribe = getDesktop()?.updater?.onStatus(listener);
  return typeof unsubscribe === "function" ? unsubscribe : () => undefined;
}

export function requestAgent<T extends AgentEvent = Extract<AgentEvent, { type: "response" }>>(
  command: RequestCommand,
  timeoutMs = 45_000,
): Promise<T> {
  const requestId = crypto.randomUUID();
  return new Promise((resolve, reject) => {
    let settled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let remaining = timeoutMs;
    let started = performance.now();
    const approvals = new Map<string, ReturnType<typeof setTimeout>>();
    const surface = command.type === "modules.invoke" ? command : undefined;
    const finish = (callback: () => void): void => {
      if (settled) return;
      settled = true;
      if (timer) clearTimeout(timer);
      for (const deadline of approvals.values()) clearTimeout(deadline);
      unsubscribe();
      callback();
    };
    const arm = (): void => {
      if (settled) return;
      started = performance.now();
      timer = setTimeout(
        () => {
          finish(() => reject(new Error("request timed out")));
        },
        Math.max(0, remaining),
      );
    };
    const resume = (id: string): void => {
      const deadline = approvals.get(id);
      if (deadline === undefined) return;
      clearTimeout(deadline);
      approvals.delete(id);
      if (approvals.size === 0) arm();
    };
    const unsubscribe = onAgentEvent((event) => {
      if (event.type === "agent.exit" || (surface && event.type === "project.changed")) {
        finish(() =>
          reject(
            new Error(
              event.type === "agent.exit" ? (event.message ?? "agent exited") : "project changed",
            ),
          ),
        );
        return;
      }
      if (
        surface &&
        event.type === "approval.requested" &&
        event.sessionId === surface.sessionId &&
        event.approval.callId === `module-ui-${surface.request.id}`
      ) {
        const approval = event.approval;
        if (!approvals.has(approval.id)) {
          if (approvals.size === 0) {
            clearTimeout(timer);
            remaining -= performance.now() - started;
          }
          approvals.set(
            approval.id,
            setTimeout(() => resume(approval.id), Math.max(0, approval.expiresAt - Date.now())),
          );
        }
        return;
      }
      if (surface && event.type === "approval.resolved" && event.sessionId === surface.sessionId) {
        resume(event.id);
        return;
      }
      if (event.type !== "response" || event.requestId !== requestId) return;
      if (!event.ok) {
        finish(() => reject(new Error(event.error ?? "request failed", { cause: event })));
        return;
      }
      finish(() => resolve(event as T));
    });
    arm();
    if (!sendAgent({ ...command, requestId } as AgentCommand)) {
      finish(() => reject(new Error("agent bridge is unavailable")));
    }
  });
}
