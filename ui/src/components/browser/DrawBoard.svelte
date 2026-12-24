<script lang="ts">
  import { untrack } from "svelte";
  import type { BrowserMark } from "../../../../shared/browser";
  import {
    COLOURS,
    type Colour,
    type Drawing,
    extendMark,
    keepsMark,
    loadPicture,
    renderDrawing,
    startMark,
    TOOL_KEYS,
    type Tool,
  } from "../../lib/browser/draw";
  import { pagePoint, type Size } from "../../lib/browser/input";
  import { t } from "../../lib/i18n.svelte";
  import type { IconName } from "../../lib/types";
  import Icon from "../Icon.svelte";

  interface Props {
    drawing: Drawing;
    viewport: Size;
    /** Width the picture is shown at, for the size of a text while it is typed. */
    width: number;
  }

  let { drawing, viewport, width }: Props = $props();

  const TOOLS: { tool: Tool; icon: IconName; name: () => string }[] = [
    { tool: "pen", icon: "brush", name: () => t("Pen") },
    { tool: "arrow", icon: "arrow-up-right", name: () => t("Arrow") },
    { tool: "box", icon: "square", name: () => t("Box") },
    { tool: "text", icon: "text", name: () => t("Text") },
  ];
  const NAMES: Record<Colour, () => string> = {
    red: () => t("Red"),
    blue: () => t("Blue"),
    green: () => t("Green"),
  };

  let board: HTMLDivElement;
  let canvas: HTMLCanvasElement;
  let field = $state<HTMLInputElement>();
  let picture = $state.raw<ImageBitmap>();
  let draft = $state.raw<BrowserMark | null>(null);
  let typing = $state<{ x: number; y: number; text: string } | null>(null);

  $effect(() => {
    let gone = false;
    let loaded: ImageBitmap | undefined;
    void loadPicture(drawing.picture).then((next) => {
      loaded = next;
      if (gone) next.close();
      else picture = next;
    });
    return () => {
      gone = true;
      loaded?.close();
    };
  });

  $effect(() => {
    const marks = draft ? [...drawing.marks, draft] : drawing.marks;
    if (picture) renderDrawing(canvas, picture, marks, viewport.width);
  });

  // The shortcuts work at once, without a click first.
  $effect(() => untrack(() => board.focus({ preventScroll: true })));
  $effect(() => field?.focus({ preventScroll: true }));

  const at = (event: PointerEvent) => pagePoint(event, canvas.getBoundingClientRect(), viewport);

  function commit(): void {
    if (!typing) return;
    const { x, y, text } = typing;
    typing = null;
    const mark: BrowserMark = { kind: "text", colour: drawing.colour, points: [{ x, y }], text };
    if (keepsMark(mark)) drawing.marks.push(mark);
  }

  function down(event: PointerEvent): void {
    if (event.button !== 0 || drawing.sending) return;
    event.preventDefault();
    drawing.asking = false;
    commit();
    board.focus({ preventScroll: true });
    if (drawing.tool === "text") {
      typing = { ...at(event), text: "" };
      return;
    }
    canvas.setPointerCapture(event.pointerId);
    draft = startMark(drawing.tool, drawing.colour, at(event));
  }

  function up(): void {
    if (draft && keepsMark(draft)) drawing.marks.push(draft);
    draft = null;
  }

  function typed(event: KeyboardEvent): void {
    event.stopPropagation();
    if (event.isComposing) return;
    if (event.key === "Enter") commit();
    else if (event.key === "Escape") typing = null;
    else return;
    board.focus({ preventScroll: true });
  }
</script>

<div class="board" bind:this={board} tabindex="-1" role="group" aria-label={t("Draw on the page")}>
  <canvas
    bind:this={canvas}
    onpointerdown={down}
    onpointermove={(event) => draft && (draft = extendMark(draft, at(event)))}
    onpointerup={up}
    onpointercancel={() => (draft = null)}
  ></canvas>

  {#if typing}
    <input
      bind:this={field}
      bind:value={typing.text}
      class="typed"
      maxlength="2000"
      aria-label={t("Text")}
      style:left={`${(typing.x / viewport.width) * 100}%`}
      style:top={`${(typing.y / viewport.height) * 100}%`}
      style:font-size={`${(18 * width) / viewport.width}px`}
      style:color={COLOURS[drawing.colour]}
      onkeydown={typed}
      onblur={commit}
    />
  {/if}

  <div class="strip" role="toolbar" aria-label={t("Drawing tools")}>
    {#each TOOLS as { tool, icon, name } (tool)}
      <button
        class="tool"
        type="button"
        aria-label={name()}
        aria-pressed={drawing.tool === tool}
        data-tooltip={`${name()} (${TOOL_KEYS[tool]})`}
        onclick={() => (drawing.tool = tool)}><Icon name={icon} size={15} /></button
      >
    {/each}
    <span class="rule" aria-hidden="true"></span>
    {#each Object.keys(COLOURS) as Colour[] as colour (colour)}
      <button
        class="tool"
        type="button"
        aria-label={NAMES[colour]()}
        aria-pressed={drawing.colour === colour}
        data-tooltip={NAMES[colour]()}
        onclick={() => (drawing.colour = colour)}
        ><span class="swatch" style:background={COLOURS[colour]}></span></button
      >
    {/each}
    <span class="rule" aria-hidden="true"></span>
    <button
      class="tool"
      type="button"
      aria-label={t("Undo")}
      data-tooltip={`${t("Undo")} (Ctrl+Z)`}
      disabled={drawing.marks.length === 0}
      onclick={() => drawing.marks.pop()}><Icon name="undo" size={15} /></button
    >
    <button
      class="tool"
      type="button"
      aria-label={t("Clear")}
      data-tooltip={t("Clear")}
      disabled={drawing.marks.length === 0}
      onclick={() => (drawing.marks = [])}><Icon name="trash" size={15} /></button
    >
  </div>
</div>

<style>
  .board {
    position: absolute;
    inset: 0;
    z-index: 1;
    outline: 0;
  }

  canvas {
    display: block;
    width: 100%;
    height: 100%;
    cursor: crosshair;
    touch-action: none;
  }

  .typed {
    position: absolute;
    width: min(260px, 60%);
    padding: 0;
    border: 0;
    outline: 1px dashed currentcolor;
    background: rgba(255, 255, 255, 0.9);
    font-family: system-ui, sans-serif;
    font-weight: 600;
    line-height: 1.2;
  }

  .strip {
    position: absolute;
    bottom: 12px;
    left: 50%;
    display: flex;
    align-items: center;
    gap: 2px;
    max-width: calc(100% - 16px);
    padding: 4px;
    overflow-x: auto;
    border-radius: calc(10px * var(--round));
    background: var(--raised);
    box-shadow:
      inset 0 0 0 1px var(--line-strong),
      0 8px 24px rgba(0, 0, 0, 0.3);
    translate: -50% 0;
    scrollbar-width: none;
  }

  .tool {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--control-sm-h);
    height: var(--control-sm-h);
    border-radius: calc(6px * var(--round));
    color: var(--text-2);
  }

  .tool:hover {
    color: var(--text);
  }

  .tool[aria-pressed="true"] {
    background: var(--raised-hover);
    box-shadow: inset 0 0 0 1px var(--line-strong);
    color: var(--text);
  }

  .tool:disabled {
    cursor: default;
    opacity: 0.35;
  }

  .swatch {
    width: 14px;
    height: 14px;
    border-radius: 50%;
  }

  .rule {
    flex: none;
    width: 1px;
    height: 18px;
    margin: 0 4px;
    background: var(--line-strong);
  }
</style>
