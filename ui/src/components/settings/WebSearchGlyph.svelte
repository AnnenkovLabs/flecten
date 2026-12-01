<script lang="ts">
  import type { WebSearchProviderId } from "../../../../shared/web-search";
  import Icon from "../Icon.svelte";

  interface Props {
    id: WebSearchProviderId;
    size?: number;
    label?: string | undefined;
  }

  interface BrandTileStyle {
    bg: string;
    fg: string;
    ring?: string;
  }

  const BRAND_STYLE: Readonly<Record<WebSearchProviderId, BrandTileStyle>> = {
    tavily: { bg: "#2B6CF6", fg: "#FFFFFF" },
    exa: { bg: "#1F40ED", fg: "#FFFFFF" },
    perplexity: { bg: "#1C7C8C", fg: "#FFFFFF" },
    linkup: { bg: "#1B6B50", fg: "#FFFFFF" },
    parallel: { bg: "#F4F2EC", fg: "#181818", ring: "rgba(0, 0, 0, 0.14)" },
    you: { bg: "#5368EE", fg: "#FFFFFF" },
    firecrawl: { bg: "#FA5D19", fg: "#FFFFFF" },
    jina: { bg: "#009191", fg: "#FFFFFF" },
    kagi: { bg: "#FFB319", fg: "#181614", ring: "rgba(0, 0, 0, 0.14)" },
    valyu: { bg: "#4F46E5", fg: "#FFFFFF" },
    brave: { bg: "#FB542B", fg: "#FFFFFF" },
    serper: { bg: "#2563EB", fg: "#FFFFFF" },
    serpapi: { bg: "linear-gradient(135deg, #377FEA 0%, #8C45EF 100%)", fg: "#FFFFFF" },
    "google-cse": { bg: "#4285F4", fg: "#FFFFFF" },
    bing: { bg: "#008373", fg: "#FFFFFF" },
    mojeek: { bg: "#68A820", fg: "#FFFFFF" },
    searxng: { bg: "#3050FF", fg: "#FFFFFF" },
    duckduckgo: { bg: "#DE5833", fg: "#FFFFFF" },
    custom: { bg: "var(--raised)", fg: "var(--text)", ring: "var(--line-strong)" },
  };

  let { id, size = 22, label }: Props = $props();
  const rawLogo = $derived(Math.max(12, Math.round(size * 0.62)));
  const logoSize = $derived(rawLogo % 2 === size % 2 ? rawLogo : rawLogo - 1);
  const iconSize = $derived(Math.max(12, Math.round(size * 0.6)));
  const radius = $derived(size <= 18 ? 5 : size <= 24 ? 6 : 8);
  const brand = $derived(BRAND_STYLE[id]);
  const logoUrl = $derived(`search-logos/${encodeURIComponent(id)}.svg`);
</script>

<span
  class="ws-glyph"
  style:width={`${size}px`}
  style:height={`${size}px`}
  style:border-radius={`${radius}px`}
  style:background={brand.bg}
  style:color={brand.fg}
  style:box-shadow={`inset 0 0 0 1px ${brand.ring ?? "rgba(255, 255, 255, 0.14)"}`}
  data-tooltip={label}
  aria-hidden="true"
>
  {#if id === "custom"}
    <Icon name="server" size={iconSize} />
  {:else}
    <span
      class="ws-glyph-logo"
      style:width={`${logoSize}px`}
      style:height={`${logoSize}px`}
      style:mask-image={`url("${logoUrl}")`}
    ></span>
  {/if}
</span>

<style>
  .ws-glyph {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    line-height: 1;
  }

  .ws-glyph-logo {
    display: block;
    flex: none;
    background-color: currentColor;
    mask-repeat: no-repeat;
    mask-position: center;
    mask-size: contain;
  }
</style>
