<script lang="ts">
  import { onMount, tick } from "svelte";
  import { t } from "../../lib/i18n.svelte";
  import { modal } from "../../lib/modal";
  import { overlayPresence } from "../../lib/overlay-presence";
  import { readImage, saveEditedImage, type PickedFile } from "../../lib/desktop";
  import { isModifier } from "../../lib/platform";
  import {
    clampPoint,
    hitTestCropHandle,
    rotatedDimensions,
    updateCropByHandle,
  } from "../../lib/image-editor/geometry";
  import { exportEditedImage, renderComposition } from "../../lib/image-editor/renderer";
  import { ImageEditorState } from "../../lib/image-editor/state.svelte";
  import type { CropHandle, CropRect, EditorTool, ImageTarget, Point } from "../../lib/image-editor/types";
  import ImageEditorHeader from "./ImageEditorHeader.svelte";
  import ImageEditorToolbar from "./ImageEditorToolbar.svelte";
  import "./image-editor.css";

  interface Props {
    target: ImageTarget;
    onClose: () => void;
    onSave: (target: ImageTarget, saved: PickedFile, previewUrl: string) => void;
  }

  let { target, onClose, onSave }: Props = $props();

  const editor = new ImageEditorState();
  let loading = $state(true);
  let saving = $state(false);
  let copied = $state(false);
  let error = $state("");
  let fileSize = $state(0);
  let imageEl = $state<HTMLImageElement | null>(null);
  let canvasEl = $state<HTMLCanvasElement | null>(null);
  let textInputEl = $state<HTMLTextAreaElement | null>(null);
  let cropCursor = $state<CropHandle>("new");
  let drawing = false;
  let cropDrag: { handle: CropHandle; origin: Point; initial: CropRect } | null = null;
  let panning = false;
  let panStart: { x: number; y: number; originX: number; originY: number } | null = null;

  const TOOL_SHORTCUTS: ReadonlyArray<EditorTool> = [
    "brush", "arrow", "highlighter", "rect", "ellipse", "text", "blur", "eraser",
  ];

  const dims = $derived.by(() => {
    if (!imageEl) return { width: 0, height: 0 };
    const rot = rotatedDimensions(imageEl.naturalWidth, imageEl.naturalHeight, editor.rotation);
    return {
      width: Math.max(1, Math.round(rot.width * editor.crop.w)),
      height: Math.max(1, Math.round(rot.height * editor.crop.h)),
    };
  });

  $effect(() => {
    const current = target;
    let cancelled = false;
    loading = true;
    error = "";
    imageEl = null;

    void (async () => {
      try {
        let src = current.previewUrl ?? "";
        if (current.path) {
          const loaded = await readImage(current.path);
          if (cancelled) return;
          if (!loaded) {
            error = t("Could not load this image.");
            loading = false;
            return;
          }
          src = loaded.dataUrl;
          fileSize = loaded.size;
        }
        if (!src) {
          error = t("Could not load this image.");
          loading = false;
          return;
        }
        const img = new Image();
        img.onload = () => {
          if (cancelled) return;
          imageEl = img;
          loading = false;
        };
        img.onerror = () => {
          if (cancelled) return;
          error = t("Could not decode this image.");
          loading = false;
        };
        img.src = src;
      } catch {
        if (!cancelled) {
          error = t("Could not load this image.");
          loading = false;
        }
      }
    })();

    return () => {
      cancelled = true;
    };
  });

  $effect(() => {
    const img = imageEl;
    const canvas = canvasEl;
    if (!img || !canvas) return;
    const maxEdge = 1600;
    const ratio = Math.min(1, maxEdge / Math.max(dims.width, dims.height, 1));
    const targetW = Math.max(1, Math.round(dims.width * ratio));
    const targetH = Math.max(1, Math.round(dims.height * ratio));
    if (canvas.width !== targetW || canvas.height !== targetH) {
      canvas.width = targetW;
      canvas.height = targetH;
    }
    const showBlurGuides =
      editor.mode === "edit" && !editor.cropping && (editor.tool === "blur" || editor.tool === "eraser");
    renderComposition(canvas, img, {
      rotation: editor.rotation,
      crop: editor.crop,
      annotations: editor.annotations,
      draftAnnotation: editor.draft,
      pendingCrop: editor.cropping ? editor.pendingCrop : null,
      showBlurGuides,
      cursor:
        editor.mode === "edit" && editor.hoverPoint && !editor.cropping
          ? {
              point: editor.hoverPoint,
              tool: editor.tool,
              color: editor.color,
              strokeSize: editor.strokeSize,
            }
          : null,
    });
  });

  $effect(() => {
    if (editor.textDraft) {
      void tick().then(() => textInputEl?.focus());
    }
  });

  onMount(() => {
    window.addEventListener("keydown", onDialogKeydown, true);
    return () => window.removeEventListener("keydown", onDialogKeydown, true);
  });

  function pointerToNormalized(event: PointerEvent): Point | null {
    if (!canvasEl) return null;
    const rect = canvasEl.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    return clampPoint({
      x: (event.clientX - rect.left) / rect.width,
      y: (event.clientY - rect.top) / rect.height,
    });
  }

  function onCanvasPointerDown(event: PointerEvent): void {
    if (event.button !== 0 || !canvasEl) return;
    if (editor.mode === "view") {
      if (editor.zoom <= 1) return;
      panning = true;
      panStart = {
        x: event.clientX,
        y: event.clientY,
        originX: editor.pan.x,
        originY: editor.pan.y,
      };
      canvasEl.setPointerCapture(event.pointerId);
      return;
    }
    const point = pointerToNormalized(event);
    if (!point) return;
    if (editor.cropping) {
      const handle = hitTestCropHandle(editor.pendingCrop, point);
      cropDrag = { handle, origin: point, initial: { ...editor.pendingCrop } };
      if (handle === "new") {
        editor.pendingCrop = updateCropByHandle(cropDrag.initial, "new", point, point);
      }
      canvasEl.setPointerCapture(event.pointerId);
      return;
    }
    drawing = true;
    editor.beginDraw(point);
    if (editor.tool !== "text") canvasEl.setPointerCapture(event.pointerId);
  }

  function onCanvasPointerMove(event: PointerEvent): void {
    if (panning && panStart) {
      editor.pan = {
        x: panStart.originX + (event.clientX - panStart.x),
        y: panStart.originY + (event.clientY - panStart.y),
      };
      return;
    }
    const point = pointerToNormalized(event);
    if (!point) return;
    if (editor.mode === "edit") editor.hoverPoint = point;
    if (cropDrag) {
      editor.pendingCrop = updateCropByHandle(cropDrag.initial, cropDrag.handle, cropDrag.origin, point);
      return;
    }
    if (editor.cropping) {
      cropCursor = hitTestCropHandle(editor.pendingCrop, point);
      return;
    }
    if (!drawing) return;
    editor.continueDraw(point, event.shiftKey);
  }

  function onCanvasPointerUp(event: PointerEvent): void {
    if (panning) {
      panning = false;
      panStart = null;
      if (canvasEl?.hasPointerCapture(event.pointerId)) canvasEl.releasePointerCapture(event.pointerId);
      return;
    }
    if (cropDrag) {
      cropDrag = null;
      if (canvasEl?.hasPointerCapture(event.pointerId)) canvasEl.releasePointerCapture(event.pointerId);
      return;
    }
    if (!drawing) return;
    drawing = false;
    editor.endDraw();
    if (canvasEl?.hasPointerCapture(event.pointerId)) canvasEl.releasePointerCapture(event.pointerId);
  }

  function onCanvasDoubleClick(): void {
    if (editor.mode !== "view") return;
    if (editor.zoom > 1.05) editor.resetZoom();
    else editor.setZoom(2);
  }

  function onStageWheel(event: WheelEvent): void {
    if (editor.mode !== "view") return;
    event.preventDefault();
    editor.setZoom(editor.zoom * (event.deltaY < 0 ? 1.15 : 1 / 1.15));
  }

  function onDialogKeydown(event: KeyboardEvent): void {
    if (event.isComposing || event.keyCode === 229) return;
    const typingText = document.activeElement === textInputEl;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      if (editor.textDraft) {
        editor.textDraft = null;
        return;
      }
      if (editor.cropping) {
        editor.toggleCrop();
        return;
      }
      if (editor.mode === "edit" && !editor.dirty) {
        editor.exitEdit();
        return;
      }
      onClose();
      return;
    }
    if (typingText) return;
    if (editor.mode === "edit") {
      if (isModifier(event)) {
        // Use physical event.code so Ctrl+Z / Ctrl+Y work on Cyrillic and any other keyboard layout.
        if (event.code === "KeyZ" && !event.shiftKey) {
          event.preventDefault();
          event.stopPropagation();
          editor.undo();
        } else if ((event.code === "KeyZ" && event.shiftKey) || event.code === "KeyY") {
          event.preventDefault();
          event.stopPropagation();
          editor.redo();
        } else if (event.code === "Enter") {
          event.preventDefault();
          event.stopPropagation();
          void saveChanges();
        }
        return;
      }
      if (!event.altKey && !event.ctrlKey && !event.metaKey && event.code.startsWith("Digit")) {
        const index = Number(event.code.slice(5)) - 1;
        const shortcutTool = TOOL_SHORTCUTS[index];
        if (shortcutTool) {
          event.preventDefault();
          event.stopPropagation();
          editor.selectTool(shortcutTool);
        }
      }
      return;
    }
    if (event.key === "+" || event.key === "=") {
      event.preventDefault();
      editor.setZoom(editor.zoom * 1.25);
    } else if (event.key === "-") {
      event.preventDefault();
      editor.setZoom(editor.zoom / 1.25);
    } else if (event.code === "Digit0") {
      event.preventDefault();
      editor.resetZoom();
    } else if (event.code === "KeyE" && !loading && !error) {
      event.preventDefault();
      editor.enterEdit();
    }
  }

  function onTextKeydown(event: KeyboardEvent): void {
    if (event.isComposing || event.keyCode === 229) return;
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      editor.commitTextDraft();
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      editor.textDraft = null;
    }
  }

  async function copyImage(): Promise<void> {
    if (!imageEl || typeof ClipboardItem === "undefined") return;
    try {
      const dataUrl = exportEditedImage(imageEl, editor.rotation, editor.crop, editor.annotations);
      const blob = await (await fetch(dataUrl)).blob();
      await navigator.clipboard.write([new ClipboardItem({ [blob.type || "image/png"]: blob })]);
      copied = true;
      setTimeout(() => (copied = false), 1500);
    } catch {
      error = t("Could not copy image to clipboard.");
    }
  }

  async function saveChanges(): Promise<void> {
    if (!imageEl || saving) return;
    editor.commitTextDraft();
    if (editor.cropping) editor.applyCrop();
    if (!editor.dirty) {
      onClose();
      return;
    }
    saving = true;
    error = "";
    try {
      const dataUrl = exportEditedImage(imageEl, editor.rotation, editor.crop, editor.annotations);
      const saved = await saveEditedImage(dataUrl, target.name);
      if (!saved) {
        error = t("Could not save the edited image.");
        saving = false;
        return;
      }
      onSave(target, saved, dataUrl);
      onClose();
    } catch (err) {
      error = err instanceof Error ? err.message : t("Could not save the edited image.");
      saving = false;
    }
  }
</script>

<dialog
  class="ie-modal st-dialog"
  use:modal
  transition:overlayPresence|global
  aria-label={target.label}
  oncancel={(event) => {
    event.preventDefault();
    onClose();
  }}
  onclick={(event) => {
    if (event.target === event.currentTarget && editor.mode === "view") onClose();
  }}
>
  <ImageEditorHeader
    {target}
    {editor}
    width={dims.width}
    height={dims.height}
    {fileSize}
    {loading}
    {saving}
    {copied}
    hasError={Boolean(error)}
    onCopy={() => void copyImage()}
    onSave={() => void saveChanges()}
    {onClose}
  />

  <div
    class="ie-stage"
    class:is-editing={editor.mode === "edit"}
    class:is-zoomed={editor.mode === "view" && editor.zoom > 1}
    onwheel={onStageWheel}
  >
    {#if loading}
      <p class="ie-state" role="status">{t("Loading image…")}</p>
    {:else if error}
      <p class="ie-state is-error" role="alert">{error}</p>
    {:else}
      <div
        class="ie-canvas-wrap"
        style:transform={editor.mode === "view"
          ? `translate(${editor.pan.x}px, ${editor.pan.y}px) scale(${editor.zoom})`
          : undefined}
      >
        <canvas
          bind:this={canvasEl}
          class="ie-canvas"
          class:is-tool-text={editor.mode === "edit" && editor.tool === "text" && !editor.cropping}
          class:is-tool-eraser={editor.mode === "edit" && editor.tool === "eraser" && !editor.cropping}
          class:is-tool-draw={editor.mode === "edit" && !editor.cropping && editor.tool !== "text" && editor.tool !== "eraser"}
          class:is-crop-move={editor.cropping && cropCursor === "move"}
          class:is-crop-nwse={editor.cropping && (cropCursor === "nw" || cropCursor === "se")}
          class:is-crop-nesw={editor.cropping && (cropCursor === "ne" || cropCursor === "sw")}
          class:is-crop-new={editor.cropping && cropCursor === "new"}
          onpointerdown={onCanvasPointerDown}
          onpointermove={onCanvasPointerMove}
          onpointerup={onCanvasPointerUp}
          onpointercancel={onCanvasPointerUp}
          onpointerleave={() => (editor.hoverPoint = null)}
          ondblclick={onCanvasDoubleClick}
        ></canvas>
        {#if editor.mode === "edit" && editor.textDraft}
          <textarea
            bind:this={textInputEl}
            class="ie-text-overlay"
            class:is-badge={editor.textStyle === "badge"}
            rows={1}
            placeholder={t("Type text…")}
            style:left={`${editor.textDraft.position.x * 100}%`}
            style:top={`${editor.textDraft.position.y * 100}%`}
            style:--ie-text-color={editor.color}
            bind:value={editor.textDraft.value}
            onkeydown={onTextKeydown}
            onblur={() => editor.commitTextDraft()}
          ></textarea>
        {/if}
      </div>
    {/if}
  </div>

  {#if editor.mode === "edit" && !loading && !error}
    <ImageEditorToolbar {editor} imageWidth={dims.width} imageHeight={dims.height} />
  {/if}
</dialog>
