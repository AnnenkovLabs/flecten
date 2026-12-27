<script lang="ts">
  import { modelLogoUrl, resolveModelLogo } from "../lib/model-glyph";
  import { ONE_INK_LOGO_IDS } from "../lib/model-logos.generated";
  import type { ModelInfo, ProviderInfo } from "../lib/types";
  import Icon from "./Icon.svelte";

  interface Props {
    modelId: string;
    model?: Pick<ModelInfo, "name" | "apiId" | "canonicalId"> | undefined;
    provider?: Pick<ProviderInfo, "id" | "baseUrl"> | undefined;
    size?: number;
  }

  let { modelId, model, provider, size = 16 }: Props = $props();
  const logo = $derived(resolveModelLogo(modelId, model, provider));
  const fallbackSize = $derived(Math.max(12, size - 2));
</script>

<span
  class="model-glyph"
  class:is-fallback={logo === undefined}
  style:width={`${size}px`}
  style:height={`${size}px`}
  aria-hidden="true"
>
  {#if logo !== undefined && ONE_INK_LOGO_IDS.has(logo)}
    <span class="model-glyph-ink" style:mask-image={`url("${modelLogoUrl(logo)}")`}></span>
  {:else if logo !== undefined}
    <img
      class="model-glyph-img"
      src={modelLogoUrl(logo)}
      alt=""
      width={size}
      height={size}
      decoding="async"
      draggable="false"
    />
  {:else}
    <Icon name="layers" size={fallbackSize} />
  {/if}
</span>

<style>
  .model-glyph {
    display: inline-grid;
    place-items: center;
    flex: none;
    line-height: 1;
    color: var(--muted);
    user-select: none;
  }

  .model-glyph-ink {
    width: 100%;
    height: 100%;
    background: var(--text);
    mask: center / contain no-repeat;
  }

  .model-glyph-img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
</style>
