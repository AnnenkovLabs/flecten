<script lang="ts">
  import { HugeiconsIcon } from "@hugeicons/svelte";
  import { ICONS } from "../lib/icons";
  import { themeState } from "../lib/theme.svelte";
  import type { IconName } from "../lib/types";
  import PrismIcon from "./themes/PrismIcon.svelte";

  const PRISM_ICONS = new Set<IconName>([
    "panel-left",
    "panel-left-close",
    "panel-left-open",
    "edit",
    "plus",
    "search",
    "folder",
    "folder-open",
    "settings",
    "trash",
    "copy",
    "arrow-up",
    "chevron-right",
    "chevron-down",
    "more",
    "layers",
    "x",
    "spark",
    "kanban",
  ]);

  interface Props {
    name: IconName;
    size?: number;
    stroke?: number;
    class?: string;
  }

  let { name, size = 18, stroke = 1.7, class: className = "" }: Props = $props();
  const strokeProps = $derived(name === "mark" || name === "lines" || name === "flamewake" ? {} : { strokeWidth: stroke });
  const usePrism = $derived(themeState.current === "obsidian-prism" && PRISM_ICONS.has(name));
</script>

{#if usePrism}
  <PrismIcon {name} {size} {stroke} class={className} />
{:else}
  {#key name}
    <HugeiconsIcon
      icon={ICONS[name]}
      {size}
      {...strokeProps}
      color="currentColor"
      class="icon {className}"
      aria-hidden="true"
      focusable="false"
    />
  {/key}
{/if}
