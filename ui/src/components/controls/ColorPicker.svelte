<script lang="ts">
  import { onDestroy } from "svelte";
  import { CopyFeedback } from "../../lib/clipboard.svelte";
  import { t } from "../../lib/i18n.svelte";
  import {
    type ColorFormat,
    contrastRatio,
    formatColor,
    hexToRgb,
    hslToRgb,
    hsvToRgb,
    parseColorInput,
    parseHexColor,
    pickOnColor,
    rgbToHex,
    rgbToHsl,
    rgbToHsv,
  } from "../../lib/themes/color-math";
  import FloatingMenu from "../FloatingMenu.svelte";
  import Icon from "../Icon.svelte";
  import "./color-picker.css";

  interface Props {
    value: string;
    label: string;
    swatches?: readonly string[];
    contrastAgainst?: string | undefined;
    disabled?: boolean;
    onchange: (hex: string) => void;
  }

  type EyeDropperCtor = new () => { open: () => Promise<{ sRGBHex: string }> };

  const FORMATS: readonly ColorFormat[] = ["hex", "rgb", "hsl"];

  let {
    value,
    label,
    swatches = [],
    contrastAgainst = undefined,
    disabled = false,
    onchange,
  }: Props = $props();

  const normalized = $derived(parseHexColor(value) ?? "#b7a1e8");
  let open = $state(false);
  let format = $state<ColorFormat>("hex");
  let trigger = $state<HTMLButtonElement | null>(null);
  let areaEl = $state<HTMLDivElement | null>(null);
  let hueEl = $state<HTMLDivElement | null>(null);
  let draggingArea = $state(false);
  let draggingHue = $state(false);

  // Preserve HSV hue internally so dragging to black/white never snaps hue back to red.
  let hue = $state(260);
  let sat = $state(30);
  let val = $state(91);
  let hexDraft = $state("");
  let hexFocused = $state(false);

  const copy = new CopyFeedback();
  onDestroy(() => copy.dispose());

  const eyeDropperAvailable = $derived(typeof getEyeDropper() === "function");
  const rgb = $derived(hexToRgb(normalized));
  const hsl = $derived(rgbToHsl(rgb));
  const pureHueHex = $derived(rgbToHex(hsvToRgb({ h: hue, s: 100, v: 100 })));
  const contrast = $derived(contrastAgainst ? contrastRatio(normalized, contrastAgainst) : null);
  const contrastGrade = $derived(
    contrast === null ? "" : contrast >= 7 ? "AAA" : contrast >= 4.5 ? "AA" : "",
  );

  $effect(() => {
    const currentHex = rgbToHex(hsvToRgb({ h: hue, s: sat, v: val }));
    if (normalized !== currentHex) {
      const next = rgbToHsv(hexToRgb(normalized));
      if (next.s > 0.5 && next.v > 0.5) hue = next.h;
      sat = next.s;
      val = next.v;
    }
    if (!hexFocused) {
      hexDraft = normalized.slice(1).toUpperCase();
    }
  });

  function getEyeDropper(): EyeDropperCtor | undefined {
    const candidate = (globalThis as { EyeDropper?: unknown }).EyeDropper;
    return typeof candidate === "function" ? (candidate as EyeDropperCtor) : undefined;
  }

  function emitHsv(nextH: number, nextS: number, nextV: number): void {
    hue = Math.min(360, Math.max(0, nextH));
    sat = Math.min(100, Math.max(0, nextS));
    val = Math.min(100, Math.max(0, nextV));
    const nextHex = rgbToHex(hsvToRgb({ h: hue, s: sat, v: val }));
    if (nextHex !== normalized) onchange(nextHex);
  }

  function updateAreaFromPointer(clientX: number, clientY: number): void {
    if (!areaEl) return;
    const rect = areaEl.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    const x = Math.min(1, Math.max(0, (clientX - rect.left) / rect.width));
    const y = Math.min(1, Math.max(0, (clientY - rect.top) / rect.height));
    emitHsv(hue, x * 100, (1 - y) * 100);
  }

  function updateHueFromPointer(clientX: number): void {
    if (!hueEl) return;
    const rect = hueEl.getBoundingClientRect();
    if (rect.width <= 0) return;
    const x = Math.min(1, Math.max(0, (clientX - rect.left) / rect.width));
    emitHsv(x * 360, sat, val);
  }

  function onAreaPointerDown(event: PointerEvent): void {
    if (event.button !== 0 || !areaEl) return;
    event.preventDefault();
    draggingArea = true;
    areaEl.focus({ preventScroll: true });
    areaEl.setPointerCapture(event.pointerId);
    updateAreaFromPointer(event.clientX, event.clientY);
  }

  function onAreaPointerMove(event: PointerEvent): void {
    if (!draggingArea) return;
    updateAreaFromPointer(event.clientX, event.clientY);
  }

  function onAreaPointerUp(event: PointerEvent): void {
    if (!draggingArea) return;
    draggingArea = false;
    if (areaEl?.hasPointerCapture(event.pointerId)) {
      areaEl.releasePointerCapture(event.pointerId);
    }
  }

  function onAreaKeydown(event: KeyboardEvent): void {
    const step = event.shiftKey ? 10 : 1;
    if (event.key === "ArrowRight") emitHsv(hue, sat + step, val);
    else if (event.key === "ArrowLeft") emitHsv(hue, sat - step, val);
    else if (event.key === "ArrowUp") emitHsv(hue, sat, val + step);
    else if (event.key === "ArrowDown") emitHsv(hue, sat, val - step);
    else if (event.key === "Home") emitHsv(hue, 0, val);
    else if (event.key === "End") emitHsv(hue, 100, val);
    else if (event.key === "PageUp") emitHsv(hue, sat, val + 10);
    else if (event.key === "PageDown") emitHsv(hue, sat, val - 10);
    else return;
    event.preventDefault();
  }

  function onHuePointerDown(event: PointerEvent): void {
    if (event.button !== 0 || !hueEl) return;
    event.preventDefault();
    draggingHue = true;
    hueEl.focus({ preventScroll: true });
    hueEl.setPointerCapture(event.pointerId);
    updateHueFromPointer(event.clientX);
  }

  function onHuePointerMove(event: PointerEvent): void {
    if (!draggingHue) return;
    updateHueFromPointer(event.clientX);
  }

  function onHuePointerUp(event: PointerEvent): void {
    if (!draggingHue) return;
    draggingHue = false;
    if (hueEl?.hasPointerCapture(event.pointerId)) {
      hueEl.releasePointerCapture(event.pointerId);
    }
  }

  function onHueKeydown(event: KeyboardEvent): void {
    const step = event.shiftKey ? 10 : 1;
    if (event.key === "ArrowRight" || event.key === "ArrowUp") emitHsv(hue + step, sat, val);
    else if (event.key === "ArrowLeft" || event.key === "ArrowDown") emitHsv(hue - step, sat, val);
    else if (event.key === "Home") emitHsv(0, sat, val);
    else if (event.key === "End") emitHsv(360, sat, val);
    else return;
    event.preventDefault();
  }

  function onHexInput(raw: string): void {
    hexDraft = raw;
    const candidate = raw.trim();
    if (candidate.length >= 6) {
      const parsed = parseColorInput(candidate);
      if (parsed && parsed !== normalized) onchange(parsed);
    }
  }

  function commitHex(): void {
    const parsed = parseColorInput(hexDraft);
    if (parsed) {
      if (parsed !== normalized) onchange(parsed);
      hexDraft = parsed.slice(1).toUpperCase();
    } else {
      hexDraft = normalized.slice(1).toUpperCase();
    }
  }

  function updateRgbChannel(channel: "r" | "g" | "b", raw: string): void {
    const num = Number(raw);
    if (!Number.isFinite(num)) return;
    const next = { ...rgb, [channel]: Math.min(255, Math.max(0, Math.round(num))) };
    onchange(rgbToHex(next));
  }

  function updateHslChannel(channel: "h" | "s" | "l", raw: string): void {
    const num = Number(raw);
    if (!Number.isFinite(num)) return;
    const limit = channel === "h" ? 360 : 100;
    const next = { ...hsl, [channel]: Math.min(limit, Math.max(0, Math.round(num))) };
    const nextHex = rgbToHex(hslToRgb(next));
    if (channel === "h") hue = next.h;
    onchange(nextHex);
  }

  function onNumericKeydown(
    event: KeyboardEvent,
    current: number,
    max: number,
    apply: (next: number) => void,
  ): void {
    if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
    event.preventDefault();
    const step = event.shiftKey ? 10 : 1;
    const delta = event.key === "ArrowUp" ? step : -step;
    apply(Math.min(max, Math.max(0, current + delta)));
  }

  async function pickFromScreen(): Promise<void> {
    const Ctor = getEyeDropper();
    if (!Ctor) return;
    try {
      const result = await new Ctor().open();
      const parsed = parseHexColor(result.sRGBHex);
      if (parsed) onchange(parsed);
    } catch {
      // User canceled eyedropper selection.
    }
  }

  function closePopover(restoreFocus = false): void {
    open = false;
    if (restoreFocus) trigger?.focus({ preventScroll: true });
  }
</script>

<button
  bind:this={trigger}
  type="button"
  class="cp-trigger"
  class:is-open={open}
  {disabled}
  aria-label={t("Pick color: {0}", [label])}
  aria-haspopup="dialog"
  aria-expanded={open}
  onclick={() => (open = !open)}
>
  <span class="cp-trigger-swatch" style:background={normalized} aria-hidden="true"></span>
  <span class="cp-trigger-hex">{normalized.toUpperCase()}</span>
  <span class="cp-trigger-caret" aria-hidden="true"><Icon name="chevron-down" size={13} /></span>
</button>

{#if open && trigger}
  <FloatingMenu
    anchor={trigger}
    label={t("Color picker")}
    width={276}
    maxHeight={460}
    preferred="below"
    onClose={() => closePopover(false)}
    onkeydown={(event) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        closePopover(true);
      }
    }}
  >
    <div class="cp-popover">
      <div
        bind:this={areaEl}
        class="cp-area"
        class:is-dragging={draggingArea}
        role="slider"
        tabindex="0"
        aria-label={t("Saturation and brightness")}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(sat)}
        aria-valuetext={`${Math.round(sat)}%, ${Math.round(val)}%`}
        style:background={pureHueHex}
        onpointerdown={onAreaPointerDown}
        onpointermove={onAreaPointerMove}
        onpointerup={onAreaPointerUp}
        onpointercancel={onAreaPointerUp}
        onkeydown={onAreaKeydown}
      >
        <span
          class="cp-area-thumb"
          style:left={`${sat}%`}
          style:top={`${100 - val}%`}
          style:background={normalized}
          aria-hidden="true"
        ></span>
      </div>

      <div class="cp-hue-row">
        <span class="cp-preview-dot" style:background={normalized} aria-hidden="true"></span>
        <div
          bind:this={hueEl}
          class="cp-hue"
          role="slider"
          tabindex="0"
          aria-label={t("Hue")}
          aria-valuemin={0}
          aria-valuemax={360}
          aria-valuenow={Math.round(hue)}
          onpointerdown={onHuePointerDown}
          onpointermove={onHuePointerMove}
          onpointerup={onHuePointerUp}
          onpointercancel={onHuePointerUp}
          onkeydown={onHueKeydown}
        >
          <span
            class="cp-hue-thumb"
            style:left={`${(hue / 360) * 100}%`}
            style:background={pureHueHex}
            aria-hidden="true"
          ></span>
        </div>
      </div>

      <div class="cp-toolbar">
        <div class="cp-formats" role="radiogroup" aria-label={t("Color format")}>
          {#each FORMATS as item (item)}
            <button
              type="button"
              role="radio"
              aria-checked={format === item}
              class="cp-format-btn"
              class:is-active={format === item}
              onclick={() => (format = item)}
            >
              {item.toUpperCase()}
            </button>
          {/each}
        </div>

        <div class="cp-tools">
          {#if contrast !== null}
            <span
              class="cp-contrast"
              class:is-low={contrast < 4.5}
              data-tooltip={t("Contrast {0}:1", [contrast.toFixed(1)])}
            >
              <span>{contrast.toFixed(1)}</span>
              {#if contrastGrade}<span class="cp-contrast-grade">{contrastGrade}</span>{/if}
            </span>
          {/if}
          {#if eyeDropperAvailable}
            <button
              type="button"
              class="cp-tool-btn"
              aria-label={t("Pick color from screen")}
              data-tooltip={t("Pick color from screen")}
              onclick={() => void pickFromScreen()}
            >
              <Icon name="eyedropper" size={14} />
            </button>
          {/if}
          <button
            type="button"
            class="cp-tool-btn"
            class:is-copied={copy.copied}
            aria-label={t("Copy color")}
            data-tooltip={t("Copy color")}
            onclick={() => void copy.copy(formatColor(normalized, format))}
          >
            <Icon name={copy.copied ? "check" : "copy"} size={13} />
          </button>
        </div>
      </div>

      {#if format === "hex"}
        <label class="cp-hex-wrap">
          <span class="cp-hex-prefix" aria-hidden="true">#</span>
          <input
            class="cp-hex-input"
            type="text"
            spellcheck="false"
            aria-label={t("Hex color value")}
            value={hexDraft}
            onfocus={() => (hexFocused = true)}
            oninput={(event) => onHexInput(event.currentTarget.value)}
            onblur={() => {
              hexFocused = false;
              commitHex();
            }}
            onkeydown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                commitHex();
              } else if (event.key === "Escape") {
                event.preventDefault();
                event.stopPropagation();
                hexDraft = normalized.slice(1).toUpperCase();
                event.currentTarget.blur();
              }
            }}
          />
        </label>
      {:else if format === "rgb"}
        <div class="cp-channels">
          {#each [
            { key: "r", label: "R", value: rgb.r },
            { key: "g", label: "G", value: rgb.g },
            { key: "b", label: "B", value: rgb.b },
          ] as ch (ch.key)}
            <label class="cp-channel">
              <input
                class="cp-channel-input"
                type="text"
                inputmode="numeric"
                aria-label={ch.label}
                value={ch.value}
                oninput={(event) => updateRgbChannel(ch.key as "r" | "g" | "b", event.currentTarget.value)}
                onkeydown={(event) =>
                  onNumericKeydown(event, ch.value, 255, (next) =>
                    updateRgbChannel(ch.key as "r" | "g" | "b", String(next)),
                  )
                }
              />
              <span class="cp-channel-label">{ch.label}</span>
            </label>
          {/each}
        </div>
      {:else}
        <div class="cp-channels">
          {#each [
            { key: "h", label: "H", value: hsl.h, max: 360 },
            { key: "s", label: "S", value: hsl.s, max: 100 },
            { key: "l", label: "L", value: hsl.l, max: 100 },
          ] as ch (ch.key)}
            <label class="cp-channel">
              <input
                class="cp-channel-input"
                type="text"
                inputmode="numeric"
                aria-label={ch.label}
                value={ch.value}
                oninput={(event) => updateHslChannel(ch.key as "h" | "s" | "l", event.currentTarget.value)}
                onkeydown={(event) =>
                  onNumericKeydown(event, ch.value, ch.max, (next) =>
                    updateHslChannel(ch.key as "h" | "s" | "l", String(next)),
                  )
                }
              />
              <span class="cp-channel-label">{ch.label}</span>
            </label>
          {/each}
        </div>
      {/if}

      {#if swatches.length > 0}
        <div class="cp-swatches" role="group" aria-label={t("Preset colors")}>
          {#each swatches as swatch (swatch)}
            {@const active = swatch.toLowerCase() === normalized}
            <button
              type="button"
              class="cp-swatch"
              style:background={swatch}
              style:color={pickOnColor(swatch)}
              aria-label={swatch.toUpperCase()}
              aria-pressed={active}
              data-tooltip={swatch.toUpperCase()}
              onclick={() => onchange(swatch)}
            >
              {#if active}
                <Icon name="check" size={11} stroke={2.4} />
              {/if}
            </button>
          {/each}
        </div>
      {/if}
    </div>
  </FloatingMenu>
{/if}
