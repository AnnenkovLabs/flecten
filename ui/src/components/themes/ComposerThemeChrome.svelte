<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { themeState } from "../../lib/theme.svelte";
  import PrismCompanions from "./PrismCompanions.svelte";
  import PrismComposerRim from "./PrismComposerRim.svelte";

  interface Props {
    placement: "above" | "inside";
    running: boolean;
    hideCompanions?: boolean;
    onAddContext?: (() => void) | undefined;
  }

  let { placement, running, hideCompanions = false, onAddContext }: Props = $props();
</script>

{#if placement === "above"}
  {#if themeState.current === "obsidian-prism" && themeState.prism.companions}
    <PrismCompanions {running} hidden={hideCompanions} />
  {/if}
{:else}
  {#if themeState.current === "obsidian-prism" && themeState.prism.shaders}
    <PrismComposerRim {running} />
  {/if}
  {#if themeState.current === "minimalism" && onAddContext}
    <div class="cursor-context-strip">
      <button class="cursor-context-btn" type="button" onclick={onAddContext}>
        <span class="cursor-at" aria-hidden="true">@</span>
        <span>{t("Add context")}</span>
      </button>
    </div>
  {/if}
{/if}

<style>
  .cursor-context-strip {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 2px 6px;
    margin-bottom: 4px;
    border-bottom: 1px solid rgba(255, 255, 255, 0.06);
  }

  .cursor-context-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 22px;
    padding: 0 7px;
    border-radius: 4px;
    background: rgba(255, 255, 255, 0.04);
    box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.09);
    color: var(--muted);
    font-size: 11.5px;
    font-weight: 500;
    transition: background var(--t-touch) var(--ease), color var(--t-touch) var(--ease);
  }

  .cursor-context-btn:hover {
    background: rgba(255, 255, 255, 0.08);
    color: var(--text);
  }

  .cursor-at {
    font-family: var(--mono);
    font-size: 11px;
    opacity: 0.8;
  }
</style>
