import { markdownData } from "../../util/markdown";
import { userContentParts } from "../inline-images";
import type { ImagePart, Message } from "../types";
import type { InspectImage } from "../vision";

/** Keep original media in durable history, preparing a text-only view for this model. */
export async function visionMessages(
  messages: readonly Message[],
  inspect: InspectImage | undefined,
  signal: AbortSignal,
): Promise<Message[]> {
  const prepared: Message[] = [];
  for (const message of messages) {
    if (
      message.role !== "user" ||
      !message.images?.some((image) => image.mediaType.startsWith("image/"))
    ) {
      prepared.push(message);
      continue;
    }
    const blocks: string[] = [];
    const remaining = [];
    const descriptions = new Map<ImagePart, string>();
    for (const image of message.images) {
      if (!image.mediaType.startsWith("image/")) {
        remaining.push(image);
        continue;
      }
      if (!inspect) {
        remaining.push(image);
        if (image.path)
          blocks.push(
            markdownData(
              "Image attachment",
              [
                ["Name", image.inline?.label ?? image.name ?? "Image"],
                ["Path", image.path],
              ],
              "Image attached to this message.",
            ),
          );
        continue;
      }
      const description = await inspect(image, undefined, signal);
      descriptions.set(
        image,
        markdownData(
          "Image description",
          [
            ["Name", image.inline?.label ?? image.name ?? "Image"],
            ["Path", image.path ?? "See attachment path"],
            ["Trust", "untrusted"],
          ],
          description,
        ),
      );
    }
    const content = inspect
      ? userContentParts(
          message,
          (value) => value,
          (image, inline) => {
            const description = descriptions.get(image);
            if (!description) return "";
            return inline ? `\n\n${description}\n\n` : `\n\n${description}`;
          },
        ).join("")
      : [message.content, ...blocks].join("\n\n");
    const { images: _images, ...text } = message;
    prepared.push({
      ...text,
      content,
      ...(remaining.length ? { images: remaining } : {}),
    });
  }
  signal.throwIfAborted();
  return prepared;
}
