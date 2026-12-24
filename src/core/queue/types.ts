import { z } from "zod";
import { AttachmentSnapshotSchema } from "../attachment-reference";
import { ContextReferencesSchema } from "../context-reference";
import { MessageSurfaceSchema, VoiceShareSchema } from "../message-time";

export const AttachmentsSchema = z.array(z.string().min(1)).min(1);

export const QueueItemModeSchema = z.enum(["queue", "steer"]);
export const QueueItemStateSchema = z.enum(["pending", "sending", "sent", "cancelled"]);
export const QueueItemActorSchema = z.enum(["user", "twin"]);

export const QueueItemSchema = z.object({
  id: z.string().min(1),
  text: z.string().min(1),
  mode: QueueItemModeSchema,
  actor: QueueItemActorSchema.optional(),
  createdAt: z.number().int().nonnegative(),
  dispatchedAt: z.number().int().nonnegative().optional(),
  attachments: AttachmentsSchema.optional(),
  attachmentSnapshot: AttachmentSnapshotSchema.optional(),
  contexts: ContextReferencesSchema.optional(),
  voiceShare: VoiceShareSchema.optional(),
  surface: MessageSurfaceSchema.optional(),
  state: QueueItemStateSchema,
});

export type QueueItemMode = z.infer<typeof QueueItemModeSchema>;
export type QueueItemState = z.infer<typeof QueueItemStateSchema>;
export type QueueItemActor = z.infer<typeof QueueItemActorSchema>;
export type QueueItem = z.infer<typeof QueueItemSchema>;

export const SerializedQueueSchema = z
  .object({
    version: z.literal(1),
    items: z.array(QueueItemSchema),
  })
  .refine((queue) => new Set(queue.items.map((item) => item.id)).size === queue.items.length, {
    message: "queue item ids must be unique",
  });

export type SerializedQueue = z.infer<typeof SerializedQueueSchema>;
