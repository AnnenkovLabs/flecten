import {
  REMOTE_UPLOAD_MAX_BYTES,
  type RemotePairing,
  type RemoteSettingsPatch,
  type RemoteState,
} from "../../../shared/remote";
import type { MessageKey } from "./i18n/catalogs";
import type { AgentCommand, AgentEvent } from "./types";

let fallbackBridge: DesktopBridge | undefined;
let t: (key: MessageKey, values?: readonly unknown[]) => string;
let notify: (text: string) => void = () => undefined;

export function initializeDesktop(
  translate: typeof t,
  fallback?: DesktopBridge,
  onError: typeof notify = notify,
): void {
  t = translate;
  fallbackBridge = fallback;
  notify = onError;
}

export function getDesktop(): DesktopBridge | undefined {
  return typeof window !== "undefined" ? (window.desktop ?? fallbackBridge) : undefined;
}

export const MAX_PROMPT_CHARS = 200_000;

export type UpdaterState =
  "idle" | "checking" | "available" | "downloading" | "downloaded" | "error";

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

const UNSENT = {
  "too-large": "{0} (larger than 25 MiB)",
  folder: "{0} (folders cannot be sent to another computer)",
  unreachable: "{0} (connection lost)",
  unreadable: "{0} (could not be read)",
  refused: "{0} (could not be sent: {1})",
} as const satisfies Record<string, MessageKey>;

/** What reached the chat's computer, and what stayed here and why. */
export interface Delivery {
  files: PickedFile[];
  failed: { name: string; reason: keyof typeof UNSENT; detail?: string | undefined }[];
}

export interface LoadedImage {
  dataUrl: string;
  mime: string;
  size: number;
}

export interface DesktopBridge {
  setLocale?: (locale: string) => void;
  /** While the editor holds unsaved files the window stays in its folder. */
  setUnsaved?: (unsaved: boolean) => void;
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
  selectComputerProject?: (
    location: string,
    path: string,
    projectless: boolean,
    sessionId?: string,
  ) => Promise<string>;
  removeProject?: (path: string) => Promise<void>;
  revealPath?: (path: string) => Promise<void>;
  openInEditor?: (path: string, line?: number) => Promise<{ editor: string }>;
  /** A system notification; clicking it brings the window back to that chat. */
  notify?: (input: { title: string; body: string; sessionId: string }) => Promise<void>;
  pickAttachments?: () => Promise<Delivery>;
  pasteImage?: () => Promise<Delivery>;
  describePaths?: (paths: string[]) => Promise<Delivery>;
  uploadFiles?: (files: readonly File[]) => Promise<Delivery>;
  /** Saves the contents of a file that has no path. */
  saveDropped?: (name: string, bytes: ArrayBuffer) => Promise<Delivery>;
  readImage?: (path: string) => Promise<LoadedImage | null>;
  saveEditedImage?: (dataUrl: string, baseName?: string) => Promise<Delivery>;
  pathForFile?: (file: File) => string;
  findInPage?: (text: string) => Promise<number>;
  openExternal?: (url: string) => Promise<void>;
  /** Pastes the clipboard into the focused field. */
  paste?: () => Promise<void>;
  /** Writes the clipboard and takes the text back after a minute. */
  copySecret?: (text: string) => Promise<boolean>;
  agent?: {
    send(command: AgentCommand): unknown;
    /** Drops a command that has not arrived yet; only a transport that holds commands has it. */
    forget?: (requestId: string) => void;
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

/** Names every file that could not be sent in one message and returns the ones that could. */
function delivered(delivery: Delivery | undefined): PickedFile[] {
  if (delivery?.failed.length) {
    const list = delivery.failed
      .map((file) => t(UNSENT[file.reason], [file.name, file.detail]))
      .join("; ");
    notify(t("Not attached: {0}", [list]));
  }
  return delivery?.files ?? [];
}

export async function pickAttachments(): Promise<PickedFile[]> {
  return delivered(await getDesktop()?.pickAttachments?.());
}

/** Null when the clipboard holds no image, empty when it holds one that could not be sent. */
export async function pasteImage(): Promise<PickedFile[] | null> {
  const delivery = await getDesktop()?.pasteImage?.();
  const files = delivered(delivery);
  return files.length || delivery?.failed.length ? files : null;
}

export async function readImage(path: string): Promise<LoadedImage | null> {
  return (await getDesktop()?.readImage?.(path)) ?? null;
}

export async function saveEditedImage(
  dataUrl: string,
  baseName?: string,
): Promise<PickedFile | null> {
  return delivered(await getDesktop()?.saveEditedImage?.(dataUrl, baseName))[0] ?? null;
}

/** Highlights matches in the thread with Chromium find-in-page. Returns null outside Electron. */
export async function findInThread(text: string): Promise<number | null> {
  const find = getDesktop()?.findInPage;
  return find ? find(text) : null;
}

const EXTENSIONS: Record<string, string> = {
  "image/png": ".png",
  "image/jpeg": ".jpg",
  "image/webp": ".webp",
  "image/gif": ".gif",
  "image/avif": ".avif",
};

/**
 * One dropped file. Apps such as messengers and browsers may hand over only the contents, with no
 * file on disk, so those are saved first.
 */
async function place(bridge: DesktopBridge | undefined, file: File): Promise<Delivery> {
  const path = bridge?.pathForFile?.(file);
  if (path) {
    const delivery = await bridge?.describePaths?.([path]);
    if (delivery?.files.length || delivery?.failed.length) return delivery;
  } else if (bridge?.saveDropped) {
    if (file.size > REMOTE_UPLOAD_MAX_BYTES)
      return { files: [], failed: [{ name: file.name, reason: "too-large" }] };
    const bytes = await file.arrayBuffer().catch(() => undefined);
    const extension = file.name.includes(".") ? "" : (EXTENSIONS[file.type] ?? "");
    if (bytes) return bridge.saveDropped(`${file.name || "image"}${extension}`, bytes);
  }
  return { files: [], failed: [{ name: file.name, reason: "unreadable" }] };
}

/**
 * Real paths for dropped or pasted files, in their order; nothing stands for a file that could not
 * be read, which is already reported. Electron 32+ removed File.path, so the bridge asks webUtils.
 */
export async function describeDroppedFiles(files: readonly File[]): Promise<{
  accepted: (PickedFile | undefined)[];
  unsent: number;
}> {
  const bridge = getDesktop();
  if (bridge?.uploadFiles) {
    const delivery = await bridge.uploadFiles(files);
    return { accepted: delivered(delivery), unsent: delivery.failed.length };
  }
  const placed = await Promise.all(files.map((file) => place(bridge, file)));
  const failed = placed.flatMap((delivery) => delivery.failed);
  delivered({ files: [], failed });
  return { accepted: placed.map((delivery) => delivery.files[0]), unsent: failed.length };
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

type AgentListener = (event: AgentEvent) => void;
type AgentBridge = NonNullable<DesktopBridge["agent"]>;
const agentListeners = new WeakMap<AgentBridge, Set<AgentListener>>();
const detachers = new WeakMap<Set<AgentListener>, () => void>();

/** Electron deep-copies an event for every bridge subscriber, so the window holds only one. */
export function onAgentEvent(listener: AgentListener): () => void {
  const bridge = getDesktop()?.agent;
  if (!bridge) return () => undefined;
  const shared = agentListeners.get(bridge);
  const listeners = shared ?? new Set<AgentListener>();
  listeners.add(listener);
  if (!shared) {
    agentListeners.set(bridge, listeners);
    const detach = bridge.onEvent((event) => {
      for (const each of [...listeners]) each(event);
    });
    detachers.set(listeners, detach);
  }
  return () => {
    if (!listeners.delete(listener) || listeners.size > 0) return;
    agentListeners.delete(bridge);
    detachers.get(listeners)?.();
  };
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
          getDesktop()?.agent?.forget?.(requestId);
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
