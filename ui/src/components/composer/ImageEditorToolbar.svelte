<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import type { IconName } from "../../lib/icons";
  import {
    MAX_STROKE_SIZE,
    MIN_STROKE_SIZE,
    PALETTE_COLORS,
    type BlurLevel,
    type EditorTool,
  } from "../../lib/image-editor/types";
  import type { ImageEditorState } from "../../lib/image-editor/state.svelte";
  import Icon from "../Icon.svelte";

  interface Props {
    editor: ImageEditorState;
    imageWidth: number;
    imageHeight: number;
  }

  let { editor, imageWidth, imageHeight }: Props = $props();

  const tools: ReadonlyArray<{ id: EditorTool; icon: IconName; label: string; key: string }> = $derived([
    { id: "brush", icon: "brush", label: t("Brush"), key: "1" },
    { id: "arrow", icon: "arrow-up-right", label: t("Arrow"), key: "2" },
    { id: "highlighter", icon: "highlighter", label: t("Highlighter"), key: "3" },
    { id: "rect", icon: "square", label: t("Rectangle"), key: "4" },
    { id: "ellipse", icon: "circle", label: t("Circle"), key: "5" },
    { id: "text", icon: "text", label: t("Text"), key: "6" },
    { id: "blur", icon: "blur", label: t("Blur"), key: "7" },
    { id: "eraser", icon: "eraser", label: t("Eraser"), key: "8" },
  ]);

  const blurLevels: ReadonlyArray<{ id: BlurLevel; label: string }> = $derived([
    { id: "fine", label: t("Fine") },
    { id: "medium", label: t("Medium") },
    { id: "strong", label: t("Strong") },
  ]);

  const cropSize = $derived({
    w: Math.max(1, Math.round(imageWidth * editor.pendingCrop.w)),
    h: Math.max(1, Math.round(imageHeight * editor.pendingCrop.h)),
  });
</script>

<div class="ie-toolbar" role="toolbar" aria-label={t("Image editing tools")}>
  <div class="ie-context-bar">
    {#if editor.cropping}
      <div class="ie-context-group">
        <span class="ie-hint">{t("Drag corners or draw a box to crop")}</span>
        <span class="ie-badge-meta">{cropSize.w} × {cropSize.h} px</span>
      </div>
      <div class="ie-context-group">
        <button class="ie-pill-btn" type="button" onclick={() => editor.toggleCrop()}>
          {t("Cancel")}
        </button>
        <button class="ie-pill-btn is-primary" type="button" onclick={() => editor.applyCrop()}>
          <Icon name="check" size={14} />
          <span>{t("Apply crop")}</span>
        </button>
      </div>
    {:else if editor.tool === "blur"}
      <span class="ie-hint">{t("Drag on the image to pixelate an area")}</span>
      <div class="ie-segmented" role="radiogroup" aria-label={t("Blur strength")}>
        {#each blurLevels as level (level.id)}
          <button
            class="ie-seg-btn"
            class:is-active={editor.blurLevel === level.id}
            type="button"
            role="radio"
            aria-checked={editor.blurLevel === level.id}
            onclick={() => editor.setBlurLevel(level.id)}
          >
            {level.label}
          </button>
        {/each}
      </div>
    {:else if editor.tool === "eraser"}
      <span class="ie-hint">{t("Click or drag over any mark or blur to remove it")}</span>
      <button
        class="ie-pill-btn"
        type="button"
        disabled={editor.annotations.length === 0}
        onclick={() => editor.clearAnnotations()}
      >
        <Icon name="trash" size={14} />
        <span>{t("Clear marks")}</span>
      </button>
    {:else}
      <div class="ie-colors" role="radiogroup" aria-label={t("Stroke color")}>
        {#each PALETTE_COLORS as swatch (swatch)}
          <button
            class="ie-swatch"
            class:is-active={editor.color === swatch}
            type="button"
            role="radio"
            aria-checked={editor.color === swatch}
            aria-label={swatch}
            onclick={() => (editor.color = swatch)}
          >
            <span class="ie-swatch-dot" style:background={swatch}></span>
          </button>
        {/each}
      </div>
      <span class="ie-divider" aria-hidden="true"></span>
      <label class="ie-size-control">
        <span
          class="ie-size-dot"
          style:width={`${Math.max(4, Math.min(16, editor.strokeSize))}px`}
          style:height={`${Math.max(4, Math.min(16, editor.strokeSize))}px`}
          style:background={editor.color}
        ></span>
        <input
          class="ie-size-slider"
          type="range"
          min={MIN_STROKE_SIZE}
          max={MAX_STROKE_SIZE}
          value={editor.strokeSize}
          aria-label={t("Stroke width")}
          oninput={(event) => editor.setStrokeSize(Number(event.currentTarget.value))}
        />
        <span class="ie-size-val">{editor.strokeSize}</span>
      </label>
      {#if editor.tool === "text"}
        <span class="ie-divider" aria-hidden="true"></span>
        <button
          class="ie-pill-btn is-compact"
          class:is-active={editor.textStyle === "badge"}
          type="button"
          aria-pressed={editor.textStyle === "badge"}
          onclick={() => editor.toggleTextStyle()}
        >
          <span>{editor.textStyle === "badge" ? t("Filled") : t("Outline")}</span>
        </button>
      {/if}
    {/if}
  </div>

  <div class="ie-tools-row">
    <div class="ie-tool-group">
      {#each tools as item (item.id)}
        <button
          class="ie-tool-btn"
          class:is-active={!editor.cropping && editor.tool === item.id}
          type="button"
          aria-pressed={!editor.cropping && editor.tool === item.id}
          title={`${item.label} (${item.key})`}
          onclick={() => editor.selectTool(item.id)}
        >
          <Icon name={item.icon} size={17} />
          <span class="ie-tool-label">{item.label}</span>
        </button>
      {/each}
    </div>

    <span class="ie-divider" aria-hidden="true"></span>

    <div class="ie-tool-group">
      <button
        class="ie-tool-btn"
        type="button"
        title={t("Rotate 90 degrees")}
        onclick={() => editor.rotateClockwise()}
      >
        <Icon name="rotate-cw" size={17} />
        <span class="ie-tool-label">{t("Rotate")}</span>
      </button>
      <button
        class="ie-tool-btn"
        class:is-active={editor.cropping}
        type="button"
        aria-pressed={editor.cropping}
        title={t("Crop")}
        onclick={() => editor.toggleCrop()}
      >
        <Icon name="crop" size={17} />
        <span class="ie-tool-label">{t("Crop")}</span>
      </button>
    </div>
  </div>
</div>
