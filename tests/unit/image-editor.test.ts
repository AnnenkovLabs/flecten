import { describe, expect, it } from "bun:test";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
// @ts-expect-error -- shell/attachments.mjs is plain ESM without a .d.ts file.
import { readImageFile, saveEditedImageFile } from "../../shell/attachments.mjs";
import {
  imageTargetFromAttachment,
  imageTargetFromMention,
  replaceImageAttachment,
} from "../../ui/src/lib/composer/images";
import {
  arrowHeadPoints,
  composeCrop,
  constrainShapePoint,
  hitTestAnnotation,
  hitTestCropHandle,
  normalizeCrop,
  remapAnnotationsForCrop,
  rotateAnnotationsCw,
  rotatedDimensions,
  rotatePointCw,
  updateCropByHandle,
} from "../../ui/src/lib/image-editor/geometry";
import type { Annotation } from "../../ui/src/lib/image-editor/types";

const PNG_1X1_BASE64 =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

describe("image editor geometry", () => {
  it("rotates points, dimensions, and annotations 90 degrees clockwise", () => {
    expect(rotatedDimensions(800, 600, 90)).toEqual({ width: 600, height: 800 });
    expect(rotatedDimensions(800, 600, 180)).toEqual({ width: 800, height: 600 });
    expect(rotatePointCw({ x: 0.2, y: 0.3 })).toEqual({ x: 0.7, y: 0.2 });

    const annotations: Annotation[] = [
      { id: "1", kind: "brush", color: "#ff453a", width: 6, points: [{ x: 0.1, y: 0.2 }] },
      {
        id: "2",
        kind: "arrow",
        color: "#ffd60a",
        width: 6,
        from: { x: 0, y: 0 },
        to: { x: 1, y: 0 },
      },
      {
        id: "3",
        kind: "text",
        color: "#ffffff",
        size: 16,
        style: "badge",
        position: { x: 0.5, y: 0.25 },
        text: "Hi",
      },
    ];
    const rotated = rotateAnnotationsCw(annotations);
    expect(rotated[0]?.kind === "brush" && rotated[0].points[0]).toEqual({ x: 0.8, y: 0.1 });
    expect(rotated[1]?.kind === "arrow" && rotated[1].to).toEqual({ x: 1, y: 1 });
    expect(rotated[2]?.kind === "text" && rotated[2].position).toEqual({ x: 0.75, y: 0.5 });
  });

  it("composes crops and remaps annotations into the cropped frame", () => {
    const first = normalizeCrop({ x: 0.2, y: 0.2 }, { x: 0.8, y: 0.8 });
    const nested = composeCrop(first, { x: 0.5, y: 0.5, w: 0.5, h: 0.5 });
    expect(nested.x).toBeCloseTo(0.5, 5);
    expect(nested.y).toBeCloseTo(0.5, 5);
    expect(nested.w).toBeCloseTo(0.3, 5);
    expect(nested.h).toBeCloseTo(0.3, 5);

    const items: Annotation[] = [
      {
        id: "t",
        kind: "text",
        color: "#fff",
        size: 10,
        style: "outline",
        position: { x: 0.5, y: 0.5 },
        text: "Center",
      },
    ];
    const remapped = remapAnnotationsForCrop(items, { x: 0.25, y: 0.25, w: 0.5, h: 0.5 });
    expect(remapped[0]?.kind === "text" && remapped[0].position).toEqual({ x: 0.5, y: 0.5 });
  });

  it("hit-tests strokes, arrows, shapes, blur regions, and text", () => {
    const brush: Annotation = {
      id: "b",
      kind: "brush",
      color: "#ff453a",
      width: 6,
      points: [
        { x: 0.1, y: 0.1 },
        { x: 0.5, y: 0.1 },
      ],
    };
    const arrow: Annotation = {
      id: "a",
      kind: "arrow",
      color: "#ffd60a",
      width: 6,
      from: { x: 0.2, y: 0.2 },
      to: { x: 0.8, y: 0.2 },
    };
    const blur: Annotation = {
      id: "m",
      kind: "blur",
      color: "#000",
      width: 6,
      from: { x: 0.4, y: 0.4 },
      to: { x: 0.6, y: 0.6 },
    };
    const text: Annotation = {
      id: "x",
      kind: "text",
      color: "#fff",
      size: 20,
      style: "outline",
      position: { x: 0.1, y: 0.7 },
      text: "Check this",
    };

    expect(hitTestAnnotation(brush, { x: 0.3, y: 0.1 })).toBe(true);
    expect(hitTestAnnotation(brush, { x: 0.3, y: 0.9 })).toBe(false);
    expect(hitTestAnnotation(arrow, { x: 0.5, y: 0.21 })).toBe(true);
    expect(hitTestAnnotation(blur, { x: 0.5, y: 0.5 })).toBe(true);
    expect(hitTestAnnotation(blur, { x: 0.1, y: 0.1 })).toBe(false);
    expect(hitTestAnnotation(text, { x: 0.12, y: 0.72 })).toBe(true);
    expect(arrowHeadPoints({ x: 0, y: 0 }, { x: 100, y: 0 }, 16)).not.toBeNull();
    expect(arrowHeadPoints({ x: 5, y: 5 }, { x: 5, y: 5 }, 16)).toBeNull();
  });

  it("constrains Shift shapes and handles interactive crop corners and moves", () => {
    const square = constrainShapePoint("rect", { x: 0.2, y: 0.2 }, { x: 0.6, y: 0.35 });
    expect(square.x - 0.2).toBeCloseTo(square.y - 0.2, 5);

    const arrow = constrainShapePoint("arrow", { x: 0.2, y: 0.2 }, { x: 0.5, y: 0.22 });
    expect(arrow.y).toBeCloseTo(0.2, 4);

    const box = { x: 0.2, y: 0.2, w: 0.5, h: 0.4 };
    expect(hitTestCropHandle(box, { x: 0.2, y: 0.2 })).toBe("nw");
    expect(hitTestCropHandle(box, { x: 0.7, y: 0.6 })).toBe("se");
    expect(hitTestCropHandle(box, { x: 0.4, y: 0.4 })).toBe("move");
    expect(hitTestCropHandle(box, { x: 0.05, y: 0.05 })).toBe("new");

    const moved = updateCropByHandle(box, "move", { x: 0.4, y: 0.4 }, { x: 0.5, y: 0.5 });
    expect(moved).toEqual({ x: 0.3, y: 0.3, w: 0.5, h: 0.4 });

    const resized = updateCropByHandle(box, "se", { x: 0.7, y: 0.6 }, { x: 0.85, y: 0.75 });
    expect(resized.w).toBeCloseTo(0.65, 5);
    expect(resized.h).toBeCloseTo(0.55, 5);
  });
});

describe("composer image helpers", () => {
  it("builds image targets from mentions and attachments and updates replaced paths", () => {
    const fromMention = imageTargetFromMention("/tmp/shot.png", "Image 1");
    expect(fromMention).toEqual({ path: "/tmp/shot.png", label: "Image 1", name: "shot.png" });

    const att = {
      id: "att-1",
      name: "photo.jpg",
      size: 512,
      kind: "image" as const,
      path: "/tmp/photo.jpg",
    };
    const fromAtt = imageTargetFromAttachment(att);
    expect(fromAtt).not.toBeNull();
    if (!fromAtt) throw new Error("expected attachment target");
    expect(fromAtt.attachmentId).toBe("att-1");

    const updated = replaceImageAttachment(
      [att],
      fromAtt,
      { path: "/tmp/photo-edited.png", name: "photo-edited.png", size: 900, kind: "image" },
      "data:image/png;base64,abc",
    );
    expect(updated[0]?.path).toBe("/tmp/photo-edited.png");
    expect(updated[0]?.size).toBe(900);
    expect(updated[0]?.previewUrl).toBe("data:image/png;base64,abc");
  });
});

describe("shell image read/save helpers", () => {
  it("reads an image file as data URL and saves edited PNG to a private temp file", () => {
    const dir = mkdtempSync(join(tmpdir(), "flecten-ie-test-"));
    try {
      const source = join(dir, "sample.png");
      const raw = Buffer.from(PNG_1X1_BASE64, "base64");
      writeFileSync(source, raw);

      const loaded = readImageFile(source);
      expect(loaded).not.toBeNull();
      if (!loaded) throw new Error("expected loaded image");
      expect(loaded.mime).toBe("image/png");
      expect(loaded.size).toBe(raw.length);
      expect(loaded.dataUrl).toBe(`data:image/png;base64,${PNG_1X1_BASE64}`);

      // Rejects non-image extensions
      const txt = join(dir, "notes.txt");
      writeFileSync(txt, "hello");
      expect(readImageFile(txt)).toBeNull();

      const saved = saveEditedImageFile(loaded.dataUrl, "My Shot (1).png");
      expect(saved).not.toBeNull();
      if (!saved) throw new Error("expected saved image");
      expect(saved.kind).toBe("image");
      expect(saved.name).toBe("MyShot1-edited.png");
      expect(readFileSync(saved.path)).toEqual(raw);

      // Rejects unsupported data URLs
      expect(saveEditedImageFile("data:text/plain;base64,aGVsbG8=", "x")).toBeNull();
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
