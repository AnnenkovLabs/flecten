import { describe, expect, test } from "bun:test";
import {
  eventMessageImages,
  messageDisplayText,
  messageImagesFromAttachments,
  messageImagesFromInline,
  promptTitle,
  splitMessageImages,
} from "../../ui/src/lib/message-images";

describe("message-images", () => {
  const winA = "C:\\Users\\528C~1\\AppData\\Local\\Temp\\flecten-images-9EnXDF\\clipboard.png";
  const winB = "C:\\Users\\528C~1\\AppData\\Local\\Temp\\flecten-images-tywB7G\\clipboard.png";

  test("replaces pasted Windows temp @paths inline with photo tags in reading order", () => {
    const text = `@${winA}\n@${winB}`;
    const optimistic = messageImagesFromInline(text, [
      { start: 0, path: winA, label: "Image 1" },
      { start: winA.length + 2, path: winB, label: "Image 2" },
    ]);
    const split = splitMessageImages(text, optimistic);
    expect(split.trailing).toEqual([]);
    expect(split.gallery.map((img) => img.label)).toEqual(["Image 1", "Image 2"]);
    expect(split.segments).toEqual([
      { kind: "image", image: optimistic[0] as (typeof optimistic)[number], index: 0 },
      { kind: "text", text: "\n" },
      { kind: "image", image: optimistic[1] as (typeof optimistic)[number], index: 1 },
    ]);
    expect(messageDisplayText(text, optimistic)).toBe("Image 1\nImage 2");
    expect(promptTitle(text, optimistic)).toBe("Image 1");
  });

  test("projects durable attachments from session.started and keeps non-inline images trailing", () => {
    const text = `Compare @${winB} with @${winA} please`;
    const startB = text.indexOf(`@${winB}`);
    const startA = text.indexOf(`@${winA}`);
    const images = eventMessageImages({
      attachments: [
        {
          id: "a".repeat(64),
          mediaType: "image/png",
          bytes: 4200,
          name: "clipboard.png",
          inline: { start: startA, path: winA, label: "Image 1" },
        },
        {
          id: "b".repeat(64),
          mediaType: "application/pdf",
          bytes: 12000,
          name: "spec.pdf",
        },
        {
          id: "c".repeat(64),
          mediaType: "image/webp",
          bytes: 8400,
          name: "diagram.webp",
        },
        {
          id: "d".repeat(64),
          mediaType: "image/png",
          bytes: 5100,
          name: "clipboard.png",
          inline: { start: startB, path: winB, label: "Image 2" },
        },
      ],
    });

    expect(images).toHaveLength(3);
    const split = splitMessageImages(text, images);
    expect(
      split.segments.map((part) => (part.kind === "text" ? part.text : `[${part.image.label}]`)),
    ).toEqual(["Compare ", "[Image 2]", " with ", "[Image 1]", " please"]);
    expect(split.trailing).toHaveLength(1);
    expect(split.trailing[0]?.image.label).toBe("diagram.webp");
    expect(split.trailing[0]?.index).toBe(2);
    expect(split.gallery.map((img) => img.attachmentId)).toEqual([
      "d".repeat(64),
      "a".repeat(64),
      "c".repeat(64),
    ]);
  });

  test("does not match stale or ambiguous @paths, falling back to trailing image chips", () => {
    const path = "shots/bug.png";
    const images = messageImagesFromAttachments([
      {
        id: "e".repeat(64),
        mediaType: "image/png",
        bytes: 1000,
        name: "bug.png",
        inline: { start: 0, path, label: "Image 1" },
      },
    ]);
    const split = splitMessageImages(`@${path}.bak`, images);
    expect(split.segments).toEqual([{ kind: "text", text: `@${path}.bak` }]);
    expect(split.trailing).toHaveLength(1);
    expect(split.trailing[0]?.image.label).toBe("Image 1");
  });
});
