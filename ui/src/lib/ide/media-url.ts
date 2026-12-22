import {
  fileTypeFromPath,
  formatFileSize,
  type PreviewKind,
} from "../../../../shared/file-preview";
import { protocolUrl } from "../remote/state.svelte";
import type { AgentFilePreview } from "../types";

export { formatFileSize };

export function workspaceMediaUrl(path: string, revision = 0): string {
  const params = new URLSearchParams({ path, v: String(revision) });
  return protocolUrl("flecten-media", `workspace?${params.toString()}`);
}

export function sessionMediaUrl(sessionId: string, attachmentId: string): string {
  const params = new URLSearchParams({ sessionId, id: attachmentId });
  return protocolUrl("flecten-media", `session?${params.toString()}`);
}

export function resolvePreviewKind(file: AgentFilePreview | null, path: string): PreviewKind {
  if (file?.kind) return file.kind;
  if (file?.binary) {
    return fileTypeFromPath(path)?.kind ?? "binary";
  }
  const byPath = fileTypeFromPath(path);
  if (byPath && (byPath.kind === "svg" || byPath.kind === "csv")) return byPath.kind;
  return "text";
}

export function isRichBinaryKind(kind: PreviewKind): boolean {
  return (
    kind === "image" || kind === "pdf" || kind === "video" || kind === "audio" || kind === "sqlite"
  );
}

export function isDualModeKind(kind: PreviewKind): boolean {
  return kind === "svg" || kind === "csv";
}

export function formatDuration(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return "0:00";
  const whole = Math.floor(seconds);
  const hours = Math.floor(whole / 3600);
  const minutes = Math.floor((whole % 3600) / 60);
  const secs = whole % 60;
  const pad = (value: number) => String(value).padStart(2, "0");
  return hours > 0 ? `${hours}:${pad(minutes)}:${pad(secs)}` : `${minutes}:${pad(secs)}`;
}
