import { displayPath } from "../util/paths";

export interface DiagnosticItem {
  readonly file: string;
  readonly line: number;
  readonly column: number;
  readonly severity?: "error" | "warning";
  readonly code?: string;
  readonly source?: string;
  readonly message: string;
}

export type DiagnosticSnapshot = ReadonlyMap<string, readonly DiagnosticItem[]>;

export interface FileDiagnostics {
  beforeWrite(paths: readonly string[], signal?: AbortSignal): Promise<DiagnosticSnapshot>;
  afterWrite(
    paths: readonly string[],
    before: DiagnosticSnapshot,
    signal?: AbortSignal,
  ): Promise<DiagnosticItem[]>;
  /** Drains asynchronous background LSP diagnostics collected after recent writes. */
  drainPendingDiagnostics?(): DiagnosticItem[];
  /** Warms language servers in the background before the first edit. */
  warmup?(paths?: readonly string[]): void;
  inspectFile?(
    file: string,
    options?: { includeWarnings?: boolean },
    signal?: AbortSignal,
  ): Promise<readonly DiagnosticItem[] | undefined>;
  queryLsp?(
    file: string,
    method: string,
    params: Record<string, unknown>,
    signal?: AbortSignal,
  ): Promise<unknown>;
  dispose(): Promise<void>;
}

const MAX_ITEMS_PER_FILE = 8;
const MAX_TOTAL_ITEMS = 12;

export function diagnosticKey(item: DiagnosticItem): string {
  return `${item.code ?? ""}${item.message.trim()}`;
}

/** Keeps only diagnostics whose count increased after the edit, ignoring line shifts. */
export function computeDiagnosticDelta(
  before: readonly DiagnosticItem[],
  after: readonly DiagnosticItem[],
): DiagnosticItem[] {
  const counts = new Map<string, number>();
  for (const item of before) {
    const key = diagnosticKey(item);
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  const delta: DiagnosticItem[] = [];
  for (const item of after) {
    const key = diagnosticKey(item);
    const existing = counts.get(key) ?? 0;
    if (existing > 0) {
      counts.set(key, existing - 1);
      continue;
    }
    delta.push(item);
  }
  return delta;
}

export function formatDiagnosticDelta(cwd: string, items: readonly DiagnosticItem[]): string {
  if (items.length === 0) return "";
  const grouped = new Map<string, DiagnosticItem[]>();
  for (const item of items) {
    const display = displayPath(cwd, item.file);
    const bucket = grouped.get(display) ?? [];
    bucket.push(item);
    grouped.set(display, bucket);
  }

  const sections: string[] = [];
  let emitted = 0;
  let omitted = 0;

  for (const [display, list] of grouped) {
    const allowed = Math.min(MAX_ITEMS_PER_FILE, Math.max(0, MAX_TOTAL_ITEMS - emitted));
    if (allowed === 0) {
      omitted += list.length;
      continue;
    }
    const shown = list.slice(0, allowed);
    const extra = list.length - shown.length;
    emitted += shown.length;
    const lines = [
      `New diagnostics in ${display} (${list.length}):`,
      ...shown.map((item) => {
        const tag = item.code ? ` [${item.code}]` : item.source ? ` [${item.source}]` : "";
        return `- line ${item.line}:${item.column}${tag}: ${item.message}`;
      }),
    ];
    if (extra > 0) lines.push(`- ... and ${extra} more in ${display}`);
    sections.push(lines.join("\n"));
  }

  if (omitted > 0) {
    sections.push(`... and ${omitted} more new diagnostic(s) in other files.`);
  }
  return sections.join("\n\n");
}
