export const DAEMON_NAME: "flectend";
export const DAEMON_PROTOCOL_VERSION: 1;
export const DAEMON_HOST: "127.0.0.1";
export const DAEMON_RECORD_FILE: "flectend.json";
export const DAEMON_LOCK_FILE: "flectend.lock";
export const DAEMON_SUBPROTOCOL: "flecten.v1";
export const DAEMON_BEARER_SUBPROTOCOL_PREFIX: "flecten.bearer.";
export const DAEMON_RELEASE_CLOSE_CODE: 1000;
export const DAEMON_RESTART_CLOSE_CODE: 1012;

/** How a client finds the daemon of a profile: written with mode 0600, removed on shutdown. */
export interface DaemonRecord {
  readonly name: "flectend";
  readonly pid: number;
  /** Loopback origin, for example `http://127.0.0.1:43127`. */
  readonly url: string;
  /** Bearer token of this daemon instance; a new one on every start. */
  readonly token: string;
  readonly protocolVersion: number;
  readonly version: string;
  /** Identity of this daemon instance; stream cursors of another epoch cannot resume. */
  readonly epoch: string;
  readonly startedAt: string;
  /** True when the daemon lives only as long as the process that started it. */
  readonly owned: boolean;
}

export interface StreamCursor {
  epoch: string;
  cursor: number;
}

export function formatCursor(epoch: string, cursor: number): string;
export function parseCursor(value: unknown): StreamCursor | null;
export function daemonRecordPath(profile: string): string;
export function parseDaemonRecord(text: string): DaemonRecord | null;
export function readDaemonRecord(profile: string): DaemonRecord | null;
export function waitForReplacement(
  previous: DaemonRecord,
  locate: () => Promise<{ record: DaemonRecord } | null>,
  signal?: AbortSignal,
): Promise<DaemonRecord>;
