import { stat } from "node:fs/promises";
import { basename, isAbsolute, join } from "node:path";
import {
  type AttachmentReference,
  type AttachmentSnapshot,
  MAX_ATTACHMENT_FILES,
} from "../core/attachment-reference";
import { loadAttachments } from "../core/attachments";
import type { SessionOptions } from "../core/session/options";
import type { Event, ImagePart, SessionEvent } from "../core/types";
import { sessionPaths } from "../store/paths";
import { markdownData } from "../util/markdown";
import type { WorkerAttachment } from "./worker-tool";

const MAX_TRACKED_REFS = 64;

export interface ResolvedWorkerAttachments {
  readonly noteSection?: string;
  readonly attachments?: string[];
  readonly attachmentSnapshot?: AttachmentSnapshot;
}

function canDescribeImages(options: Pick<SessionOptions, "vision">): boolean {
  if (!options.vision) return false;
  const probe = options.vision as { available?: () => boolean };
  return probe.available ? probe.available() : true;
}

async function fileExists(path: string): Promise<boolean> {
  try {
    return (await stat(path)).isFile();
  } catch {
    return false;
  }
}

function mediaAttachmentBlock(part: ImagePart): string {
  return markdownData(
    "Attachment",
    [
      ["Path", part.path ?? part.name ?? "Attachment"],
      ["Kind", part.mediaType],
      ["Trust", "untrusted"],
    ],
    "Attached media. Use read with this path to inspect the image again.",
  );
}

export function appendAttachmentsNote(text: string, noteSection?: string): string {
  return noteSection ? `${text}\n\n${noteSection}` : text;
}

/** Tracks Talker's user attachments and forwards Talker-selected items + comments cleanly to Worker. */
export class WorkerAttachmentRelay {
  readonly #refsByPath = new Map<string, AttachmentReference>();
  #pendingPaths: string[] = [];

  constructor(
    private readonly cwd: string,
    private readonly parentId: string,
  ) {}

  restore(events: readonly Event[]): void {
    for (const event of events) {
      if (event.type !== "worker.event") this.noteEvent(event);
    }
  }

  noteCommandPaths(paths?: readonly string[]): void {
    if (!paths?.length) return;
    for (const raw of paths) {
      this.#pendingPaths.push(this.#normalize(raw));
    }
    if (this.#pendingPaths.length > MAX_TRACKED_REFS) {
      this.#pendingPaths.splice(0, this.#pendingPaths.length - MAX_TRACKED_REFS);
    }
  }

  noteEvent(event: SessionEvent): void {
    if (event.type !== "session.started" && event.type !== "steer.applied") return;
    const refs = event.attachments ?? event.attachmentSnapshot?.media;
    if (!refs?.length) return;
    const dir = sessionPaths(this.cwd, this.parentId).attachments;
    for (const ref of refs) {
      this.#remember(join(dir, `${ref.id}.bin`), ref);
      if (ref.name) {
        const index = this.#pendingPaths.findIndex((path) => basename(path) === ref.name);
        if (index >= 0) {
          const [matched] = this.#pendingPaths.splice(index, 1);
          if (matched) this.#remember(matched, ref);
        }
      }
    }
  }

  async resolveForWorker(
    items: readonly WorkerAttachment[] | undefined,
    workerId: string,
    options: Pick<SessionOptions, "cwd" | "loadMedia" | "saveMedia" | "modalities" | "vision">,
  ): Promise<ResolvedWorkerAttachments> {
    if (!items?.length) return {};
    const deduped: Array<{ path: string; resolved: string; comment?: string }> = [];
    const byResolved = new Map<string, { path: string; resolved: string; comment?: string }>();
    for (const item of items) {
      const resolved = this.#normalize(item.path);
      const existing = byResolved.get(resolved);
      if (existing) {
        if (!existing.comment && item.comment) existing.comment = item.comment;
        continue;
      }
      const entry = {
        path: item.path,
        resolved,
        ...(item.comment ? { comment: item.comment } : {}),
      };
      byResolved.set(resolved, entry);
      deduped.push(entry);
    }
    const noteSection = `# Attached files\n${deduped
      .map((item) => (item.comment ? `- ${item.path}: ${item.comment}` : `- ${item.path}`))
      .join("\n")}`;

    const savedParts: ImagePart[] = [];
    const diskPaths: string[] = [];
    for (const item of deduped) {
      const ref = this.#refsByPath.get(item.resolved);
      const needsSavedMedia =
        ref !== undefined &&
        options.loadMedia !== undefined &&
        options.saveMedia !== undefined &&
        (item.resolved.endsWith(".bin") || !(await fileExists(item.resolved)));
      if (needsSavedMedia && ref && options.loadMedia) {
        const loaded = await options.loadMedia(this.parentId, [ref]);
        // The worker gets a new prompt. The parent's chip offsets and source paths do not belong to it.
        for (const { inline: _inline, ...part } of loaded) savedParts.push(part);
      } else {
        diskPaths.push(item.path);
      }
    }

    if (savedParts.length === 0) {
      return {
        noteSection,
        ...(diskPaths.length ? { attachments: diskPaths } : {}),
      };
    }

    const loadedDisk =
      diskPaths.length > 0
        ? await loadAttachments(diskPaths, {
            cwd: options.cwd,
            modalities: options.modalities,
            describeImages: canDescribeImages(options),
          })
        : { parts: [] as ImagePart[], blocks: [] as string[] };
    const allParts = [...savedParts, ...loadedDisk.parts].slice(0, MAX_ATTACHMENT_FILES);
    const workerMedia = options.saveMedia ? await options.saveMedia(workerId, allParts) : [];
    const workerParts =
      workerMedia.length > 0 && options.loadMedia
        ? await options.loadMedia(workerId, workerMedia)
        : allParts;
    const blocks = [...loadedDisk.blocks, ...workerParts.map(mediaAttachmentBlock)];
    return {
      noteSection,
      attachmentSnapshot: { media: workerMedia, blocks },
    };
  }

  #normalize(raw: string): string {
    return isAbsolute(raw) ? raw : join(this.cwd, raw);
  }

  #remember(path: string, ref: AttachmentReference): void {
    this.#refsByPath.delete(path);
    this.#refsByPath.set(path, ref);
    while (this.#refsByPath.size > MAX_TRACKED_REFS) {
      const oldest = this.#refsByPath.keys().next().value;
      if (oldest === undefined) break;
      this.#refsByPath.delete(oldest);
    }
  }
}
