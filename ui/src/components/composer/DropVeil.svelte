<script lang="ts">
  import { fileDrop } from "../../lib/composer/file-drop.svelte";
  import { t } from "../../lib/i18n.svelte";
  import Icon from "../Icon.svelte";

  /** The composer that takes the files. */
  let { box }: { box: HTMLElement } = $props();

  let rect = $state.raw<DOMRect>();

  function show(node: HTMLElement): { destroy(): void } {
    // On top of everything, embedded pages included: they would swallow the drag.
    node.showPopover();
    const watch = new ResizeObserver(() => (rect = box.getBoundingClientRect()));
    watch.observe(box);
    return { destroy: () => watch.disconnect() };
  }
</script>

<div class="drop-veil" popover="manual" use:show>
  {#if rect}
    <div class="place" style:left="{rect.left}px" style:top="{rect.top}px" style:width="{rect.width}px" style:height="{rect.height}px"
      style:border-radius={getComputedStyle(box).borderRadius}>
      <p role="status">
        <Icon name="attachment" size={16} />
        {t("Drop files to attach")}{#if fileDrop.count > 1}<span class="count">{fileDrop.count}</span>{/if}
      </p>
    </div>
  {/if}
</div>

<style>
  .drop-veil {
    position: fixed;
    inset: 0;
    width: auto;
    height: auto;
    margin: 0;
    padding: 0;
    overflow: hidden;
    border: 0;
    background: transparent;
  }

  .place {
    position: absolute;
    display: grid;
    place-items: center;
    background: color-mix(in srgb, var(--raised) 88%, transparent);
    box-shadow:
      inset 0 0 0 2px var(--primary),
      0 0 0 200vmax color-mix(in srgb, var(--bg) 66%, transparent);
    animation: drop-in 140ms ease-out;
  }

  p {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 0;
    color: var(--text);
    font-size: 15px;
    font-weight: 550;
  }

  .count {
    min-width: 22px;
    padding: 1px 7px;
    border-radius: 999px;
    background: var(--primary);
    color: var(--on-primary, var(--bg));
    font-size: 12.5px;
    font-variant-numeric: tabular-nums;
    text-align: center;
  }

  @keyframes drop-in {
    from { opacity: 0; }
  }

  @media (prefers-reduced-motion: reduce) {
    .place { animation: none; }
  }
</style>
