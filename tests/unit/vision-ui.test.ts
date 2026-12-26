import { expect, test } from "bun:test";
import { getSchema } from "@tiptap/core";
import type { HistoryAttachment } from "../../shared/message-branches";
import { PROMPT_CLIPBOARD_TYPE } from "../../ui/src/lib/composer/clipboard-type";
import {
  appendImageMentions,
  imageMentions,
  pastedImageMentions,
} from "../../ui/src/lib/composer/images";
import { readPromptClipboard } from "../../ui/src/lib/composer/prompt-clipboard";
import { promptContent, promptSnapshot } from "../../ui/src/lib/composer/prompt-document";
import { promptExtensions } from "../../ui/src/lib/composer/prompt-schema";

test("image chips survive document and clipboard round trips and remain tied to actual paths", () => {
  const file = { path: "/tmp/screens/screen.png", name: "screen.png", kind: "image", size: 200 };
  const files = [file];
  const images = imageMentions(files, []);
  expect(images[0]?.label).toBe("Image 1");
  const snapshot = appendImageMentions({ text: "Inspect this", mentions: [] }, images);
  const schema = getSchema(promptExtensions);
  expect(
    promptSnapshot(schema.nodeFromJSON(promptContent(snapshot.text, snapshot.mentions))),
  ).toEqual(snapshot);
  const slice = {
    content: promptContent(snapshot.text, snapshot.mentions).content,
    openStart: 1,
    openEnd: 1,
  };
  const copied = JSON.stringify({ ...snapshot, slice });
  expect(readPromptClipboard(schema, copied, snapshot.text)?.mentions).toEqual(snapshot.mentions);
  expect(PROMPT_CLIPBOARD_TYPE).toBe("application/x-flecten-prompt");
  expect(imageMentions(files, snapshot.mentions)).toEqual([]);
  const second = imageMentions([{ ...file, path: "/tmp/another.png" }], snapshot.mentions);
  expect(second[0]?.label).toBe("Image 2");
});

test("editing legacy grouped images reserves each label without reopening source paths", () => {
  const saved: HistoryAttachment[] = [
    {
      id: "saved",
      kind: "image",
      name: "Images",
      size: 30,
      inlineImageLabels: ["Image 1", "Image 2", "Image 3"],
    },
  ];
  const files = [{ path: "new.png", name: "new.png", kind: "image", size: 10 }];
  expect(imageMentions(files, [], saved)[0]?.label).toBe("Image 4");
  expect(imageMentions(files, [], [])[0]?.label).toBe("Image 1");
});

test("pasting a copied prompt preserves free labels and shifts only collisions", () => {
  const saved = [
    {
      id: "saved",
      name: "old.png",
      size: 10,
      kind: "image" as const,
      inlineImageLabels: ["Image 1"],
    },
  ];
  const pasted = [
    { path: "a.png", kind: "image" as const, start: 0, end: 6, label: "Image 1" },
    { path: "b.png", kind: "image" as const, start: 7, end: 13, label: "Image 2" },
  ];
  const unique = pastedImageMentions(pasted, [], saved);
  expect(unique.map((item) => item.label)).toEqual(["Image 3", "Image 2"]);
  expect(pastedImageMentions(pasted, unique, saved)).toEqual(unique);
  expect(pasted[0]?.label).toBe("Image 1");
});
