import { tmpdir } from "node:os";
import { join } from "node:path";
import type { CallReply } from "../../browser/calls";
import { estimateMedia } from "../../core/media";
import type { ImagePart, ToolResult } from "../../core/types";
import type { ToolContext } from "../types";
import { prepareScratch } from "../util/scratch";

/** A reply of the browser as a tool result: the page is data, Flecten's lines are not. */
export function toolResult(reply: CallReply, output = reply.text): ToolResult {
  const notes = reply.notes.join("\n");
  const data = {
    ...(reply.taken === undefined ? {} : { taken: reply.taken }),
    ...(reply.handoffs ? { handoffs: reply.handoffs } : {}),
  };
  return {
    ok: reply.ok,
    output,
    ...(notes ? { notice: notes } : {}),
    ...(reply.error ? { error: reply.error } : {}),
    ...(Object.keys(data).length ? { data } : {}),
    provenance: { source: "web", ref: reply.url },
  };
}

/** A picture of the page: described for a model without eyes, attached otherwise. */
export async function withPicture(
  result: ToolResult,
  bytes: Uint8Array,
  context: ToolContext,
): Promise<ToolResult> {
  const jpeg = Buffer.from(bytes);
  const image: ImagePart = {
    mediaType: "image/jpeg",
    data: jpeg.toString("base64"),
    name: "browser-shot.jpg",
    estimatedTokens: estimateMedia(jpeg, "image/jpeg"),
  };
  if (context.inspectImage) {
    const description = await context.inspectImage(image, undefined, context.signal);
    return { ...result, output: `${result.output}\n\n${description}` };
  }
  if (!context.saveMedia)
    return { ok: false, output: "", error: "A picture needs session media storage." };
  return { ...result, attachments: await context.saveMedia([image]) };
}

/** Where the chat's browser saves downloads and whole values. */
export function browserFolder(context: ToolContext): string {
  return context.scratchDir ?? join(tmpdir(), "flecten-browser", context.sessionId);
}

export async function downloadFolder(context: ToolContext): Promise<string> {
  const path = browserFolder(context);
  await prepareScratch(path);
  return path;
}
