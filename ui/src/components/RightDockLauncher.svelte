<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import type { DockSurfaceId } from "../lib/workspace.svelte";
  import type { DockSurfaceDescriptor } from "../lib/workspace-surfaces";
  import Icon from "./Icon.svelte";
  import SubagentAvatar from "./SubagentAvatar.svelte";

  interface Props {
    surfaces: readonly DockSurfaceDescriptor[];
    onOpen: (id: DockSurfaceId) => void;
  }

  let { surfaces, onOpen }: Props = $props();
</script>

<nav class="dock-launcher" aria-label={t("Open a panel")} data-testid="right-dock-launcher">
  <div class="launcher-card">
    <h3>{t("Open a panel")}</h3>
    <div class="launcher-list">
      {#each surfaces as item (item.id)}
        <button class="launcher-item" type="button" onclick={() => onOpen(item.id)}>
          {#if item.avatar !== undefined}
            <SubagentAvatar variant={item.avatar} size={18} />
          {:else}
            <Icon name={item.icon} size={15} />
          {/if}
          <span class="launcher-label">{item.label}</span>
          {#if item.count !== undefined && item.count > 0}
            <span class="launcher-count">{item.count}</span>
          {/if}
        </button>
      {/each}
    </div>
  </div>
</nav>

<style>
  .dock-launcher {
    display: flex;
    flex: 1;
    align-items: center;
    justify-content: center;
    min-height: 0;
    padding: 24px;
    overflow-y: auto;
  }

  .launcher-card {
    width: 100%;
    max-width: 260px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  h3 {
    color: var(--text-2);
    font-size: 13px;
    font-weight: 550;
    text-align: center;
  }

  .launcher-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .launcher-item {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-height: 36px;
    padding: 0 12px;
    border-radius: calc(9px * var(--round));
    background: var(--surface);
    box-shadow: inset 0 1px 0 rgba(240, 239, 237, 0.04);
    color: var(--text-2);
    font-size: 13px;
    text-align: left;
    transition:
      background var(--t-touch) var(--ease),
      color var(--t-touch) var(--ease);
  }

  .launcher-item:hover,
  .launcher-item:focus-visible {
    background: var(--raised);
    color: var(--text);
  }

  .launcher-label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .launcher-count {
    flex: none;
    color: var(--muted);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
</style>
