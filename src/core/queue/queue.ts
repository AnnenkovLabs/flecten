import type { Actor } from "../../../shared/actor";
import { HarnessError } from "../../errors";
import { newId } from "../../util/ids";
import type { AttachmentSnapshot } from "../attachment-reference";
import type { ContextReference } from "../context-reference";
import {
  type QueueItem,
  type QueueItemMode,
  QueueItemSchema,
  type SerializedQueue,
  SerializedQueueSchema,
} from "./types";

function copy(item: QueueItem): QueueItem {
  return structuredClone(item);
}

function stateError(id: string, state: QueueItem["state"], action: string): HarnessError {
  return new HarnessError("invalid_input", `cannot ${action} queue item ${id} in state ${state}`);
}

export class RunQueue {
  private items: QueueItem[] = [];

  static restore(serialized: unknown): RunQueue {
    const data = SerializedQueueSchema.parse(serialized);
    const queue = new RunQueue();
    queue.items = data.items.map(copy);
    return queue;
  }

  /** Adds an item; with a client id the same message sent twice stays one item. */
  add(
    text: string,
    mode: QueueItemMode = "queue",
    attachments?: string[],
    id?: string,
    contexts?: ContextReference[],
    attachmentSnapshot?: AttachmentSnapshot,
    actor?: Actor,
    voiceShare?: number,
    orchestrator?: string,
    surface?: "vr",
  ): QueueItem {
    const existing = id === undefined ? undefined : this.items.find((entry) => entry.id === id);
    if (existing) return copy(existing);
    const item = QueueItemSchema.parse({
      id: id ?? newId("q"),
      text,
      mode,
      ...(actor ? { actor } : {}),
      ...(orchestrator ? { orchestrator } : {}),
      createdAt: Date.now(),
      state: "pending",
      ...(attachments ? { attachments: [...attachments] } : {}),
      ...(contexts ? { contexts } : {}),
      ...(attachmentSnapshot ? { attachmentSnapshot } : {}),
      ...(voiceShare === undefined ? {} : { voiceShare }),
      ...(surface === undefined ? {} : { surface }),
    });
    this.items.push(item);
    return copy(item);
  }

  edit(id: string, text: string): QueueItem {
    const item = this.find(id);
    if (item.state !== "pending") throw stateError(id, item.state, "edit");
    if (item.dispatchedAt !== undefined) throw stateError(id, "sending", "edit");
    const next = QueueItemSchema.parse({ ...item, text });
    Object.assign(item, next);
    return copy(next);
  }

  remove(id: string): QueueItem {
    const item = this.find(id);
    if (item.state !== "pending") throw stateError(id, item.state, "remove");
    if (item.dispatchedAt !== undefined) throw stateError(id, "sending", "remove");
    this.items = this.items.filter((entry) => entry.id !== id);
    return copy(item);
  }

  /** Promotes a pending item to immediate steering and moves it ahead of unpromoted items. */
  promote(id: string, dispatchedAt = Date.now()): QueueItem {
    const index = this.items.findIndex((entry) => entry.id === id);
    const item = index >= 0 ? this.items[index] : undefined;
    if (!item) throw new HarnessError("invalid_input", `queue item not found: ${id}`);
    if (item.state !== "pending") throw stateError(id, item.state, "send");
    item.mode = "steer";
    if (item.dispatchedAt === undefined) {
      item.dispatchedAt = dispatchedAt;
      const target = this.items.findIndex(
        (entry) => entry.state === "pending" && entry.dispatchedAt === undefined,
      );
      if (target >= 0 && target < index) {
        this.items.splice(index, 1);
        this.items.splice(target, 0, item);
      }
    }
    return copy(item);
  }

  /** Reverts visual dispatch markers on undelivered items after an interrupted or stopped run. */
  clearDispatched(): boolean {
    let changed = false;
    for (const item of this.items) {
      if (item.state === "pending" && item.dispatchedAt !== undefined) {
        delete item.dispatchedAt;
        changed = true;
      }
    }
    return changed;
  }

  list(): QueueItem[] {
    return this.items.map(copy);
  }

  takeNext(mode: QueueItemMode | "any" = "queue"): QueueItem | undefined {
    const next = this.items.find(
      (item) => (mode === "any" || item.mode === mode) && item.state === "pending",
    );
    if (!next) return undefined;
    return this.markSending(next.id);
  }

  takeById(id: string): QueueItem {
    const item = this.find(id);
    if (item.state !== "pending") throw stateError(id, item.state, "send");
    return this.markSending(item.id);
  }

  markSending(id: string): QueueItem {
    const item = this.find(id);
    if (item.state !== "pending") throw stateError(id, item.state, "send");
    item.state = "sending";
    return copy(item);
  }

  markSent(id: string): QueueItem {
    const item = this.find(id);
    if (item.state !== "sending") throw stateError(id, item.state, "mark sent");
    item.state = "sent";
    return copy(item);
  }

  markCancelled(id: string): QueueItem {
    const item = this.find(id);
    if (item.state !== "pending" && item.state !== "sending") {
      throw stateError(id, item.state, "cancel");
    }
    item.state = "cancelled";
    return copy(item);
  }

  /** Items that still matter after a restart: sent and cancelled ones are dropped. */
  serialize(): SerializedQueue {
    const open = this.items.filter((item) => item.state === "pending" || item.state === "sending");
    return { version: 1, items: open.map(copy) };
  }

  private find(id: string): QueueItem {
    const item = this.items.find((entry) => entry.id === id);
    if (!item) throw new HarnessError("invalid_input", `queue item not found: ${id}`);
    return item;
  }
}
