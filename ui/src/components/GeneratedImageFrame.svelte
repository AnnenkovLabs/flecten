<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { ImageProgress, SavedImage } from "../../../shared/image-generation";
  import { t } from "../lib/i18n.svelte";
  import { createSketchPlayer, type SketchPlayer } from "../lib/image-sketch/player";
  import { loadMessageImage } from "../lib/image-viewer/media";
  import { reducedMotion } from "../lib/media.svelte";
  import type { MessageImage } from "../lib/message-types";

  interface Props {
    seed: string;
    /** Requested shape, width divided by height. */
    ratio: number;
    grid: boolean;
    label: string;
    sessionId: string | undefined;
    pending: boolean;
    preview: ImageProgress["preview"];
    picture: MessageImage | undefined;
    saved: SavedImage | undefined;
    onOpen?: (() => void) | undefined;
  }
  let { seed, ratio, grid, label, sessionId, pending, preview, picture, saved, onOpen }: Props = $props();

  // Only a generation watched from this frame is animated; a picture from history just appears.
  const witnessed = untrack(() => pending);
  let src = $state("");
  let settled = $state(false);
  let missing = $state(false);
  let natural = $state<number>();
  const shape = $derived(
    grid
      ? ratio
      : (natural ?? (!witnessed && saved?.width && saved.height ? saved.width / saved.height : ratio)),
  );
  const source = $derived(preview ? `data:${preview.mediaType};base64,${preview.data}` : "");
  const key = $derived(picture ? `${picture.attachmentId ?? ""}|${picture.path}` : "");

  let player: SketchPlayer | undefined;
  let fit = () => {};
  let next: { image: HTMLImageElement; final: boolean } | undefined;
  let revealing = false;

  /** The player covers the frame; a grid frame shows the whole picture, as the final image does. */
  function contained(image: HTMLImageElement): CanvasImageSource {
    const own = image.naturalWidth / image.naturalHeight;
    if (!grid || Math.abs(own - ratio) < 0.01) return image;
    const surface = document.createElement("canvas");
    surface.width = own > ratio ? image.naturalWidth : Math.round(image.naturalHeight * ratio);
    surface.height = own > ratio ? Math.round(image.naturalWidth / ratio) : image.naturalHeight;
    surface
      .getContext("2d")
      ?.drawImage(image, (surface.width - image.naturalWidth) / 2, (surface.height - image.naturalHeight) / 2);
    return surface;
  }

  /** One reveal at a time; of the drafts that arrive meanwhile only the newest is shown. */
  async function pump(): Promise<void> {
    if (revealing) return;
    revealing = true;
    while (next && player) {
      const { image, final } = next;
      next = undefined;
      await player.reveal(contained(image), final);
      if (final) settled = true;
    }
    revealing = false;
  }

  function sketch(canvas: HTMLCanvasElement) {
    const style = getComputedStyle(canvas);
    const created = createSketchPlayer(canvas, {
      seed,
      aspect: shape,
      colors: () => ({
        ink: style.getPropertyValue("--text").trim(),
        accent: style.getPropertyValue("--primary").trim(),
      }),
      still: reducedMotion.current,
    });
    player = created;
    fit = () => {
      if (canvas.clientWidth && canvas.clientHeight)
        created.resize(canvas.clientWidth, canvas.clientHeight, Math.min(2, window.devicePixelRatio));
    };
    let onScreen = true;
    const sync = () => created.pause(!onScreen || document.hidden);
    const size = new ResizeObserver(() => fit());
    const view = new IntersectionObserver((entries) => {
      onScreen = entries.at(-1)?.isIntersecting ?? true;
      sync();
    });
    fit();
    size.observe(canvas);
    view.observe(canvas);
    document.addEventListener("visibilitychange", sync);
    void pump();
    return {
      destroy() {
        size.disconnect();
        view.disconnect();
        document.removeEventListener("visibilitychange", sync);
        player = undefined;
        created.destroy();
      },
    };
  }

  $effect(() => {
    const url = source;
    if (!url || key) return;
    const image = new Image();
    image.src = url;
    image.decode().then(
      () => {
        if (url !== source || key) return;
        next = { image, final: false };
        void pump();
      },
      // A draft that does not decode leaves the sketch running.
      () => {},
    );
  });

  $effect(() => {
    if (!key) return;
    let current = true;
    void untrack(async () => {
      if (!picture) return;
      try {
        const loaded = await loadMessageImage(picture, sessionId);
        if (!current) return;
        missing = false;
        src = loaded.src;
        natural = loaded.element.naturalWidth / loaded.element.naturalHeight;
        if (!witnessed || reducedMotion.current) {
          settled = true;
          return;
        }
        // The frame takes the picture's shape before the reveal starts.
        await tick();
        fit();
        next = { image: loaded.element, final: true };
        void pump();
      } catch {
        if (current) missing = true;
      }
    });
    return () => {
      current = false;
    };
  });
</script>

{#snippet image()}
  <img {src} alt={label} class:is-contained={grid} />
{/snippet}

<div
  class="frame"
  style:width={grid ? undefined : `${Math.min(440, 440 * shape)}px`}
  style:aspect-ratio={shape}
  role={pending ? "img" : undefined}
  aria-label={pending ? t("Picture being made: {0}", [label]) : undefined}
>
  {#if missing}
    <p class="missing">{t("The picture is no longer available")}<span>{picture?.path}</span></p>
  {:else if settled}
    {#if onOpen}
      <button type="button" aria-label={label} onclick={onOpen}>{@render image()}</button>
    {:else}
      {@render image()}
    {/if}
  {:else if witnessed}
    {#key reducedMotion.current}<canvas use:sketch></canvas>{/key}
  {/if}
</div>

<style>
  .frame {
    max-width: 100%;
    overflow: hidden;
    border: 1px solid var(--line);
    border-radius: calc(8px * var(--round));
    background: var(--surface);
  }

  canvas,
  img,
  button {
    display: block;
    width: 100%;
    height: 100%;
  }

  img {
    object-fit: cover;
  }

  img.is-contained {
    object-fit: contain;
  }

  button {
    padding: 0;
    border-radius: calc(7px * var(--round));
    cursor: zoom-in;
  }

  button:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: -2px;
  }

  .missing {
    display: grid;
    place-content: center;
    gap: 4px;
    height: 100%;
    margin: 0;
    padding: 12px;
    color: var(--muted);
    font-size: 12.5px;
    text-align: center;
    overflow-wrap: anywhere;
  }

  .missing span {
    font-family: var(--mono);
    font-size: 12px;
  }
</style>
