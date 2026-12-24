<script module lang="ts">
  // A layout switch keeps the old button alive through its outro, beside the new one.
  let mounted = 0;
</script>

<script lang="ts">
  import { onDestroy } from "svelte";
  import { useDock } from "../lib/dock/dock.svelte";
  import { t } from "../lib/i18n.svelte";
  import { shortcutLabel } from "../lib/platform";
  import FloatingMenu from "./FloatingMenu.svelte";
  import Icon from "./Icon.svelte";
  import RightDockLauncher from "./RightDockLauncher.svelte";

  const dock = useDock()!;
  let button = $state<HTMLButtonElement | null>(null);
  /** An empty panel is the new-tab page itself, so no menu opens over it. */
  const open = $derived(
    dock.launcher && !(dock.place.split() && dock.workspace.activeDockTab === null),
  );
  mounted += 1;
  onDestroy(() => {
    mounted -= 1;
    if (mounted === 0) dock.launcher = false;
  });
</script>

<button
  class="new-tab"
  type="button"
  bind:this={button}
  aria-label={t("New tab")}
  aria-haspopup="dialog"
  aria-expanded={open}
  data-tooltip={open ? undefined : `${t("New tab")} (${shortcutLabel("t")})`}
  onclick={() => (dock.launcher = !dock.launcher)}
>
  <Icon name="plus" size={14} />
</button>

{#if open}
  <FloatingMenu
    anchor={button}
    label={t("New tab")}
    width={360}
    maxHeight={460}
    preferred="below"
    onClose={() => (dock.launcher = false)}
  >
    <RightDockLauncher />
  </FloatingMenu>
{/if}

<style>
  .new-tab {
    display: grid;
    place-items: center;
    width: var(--control-sm-h);
    height: var(--control-sm-h);
    flex: none;
    border-radius: calc(6px * var(--round));
    color: var(--muted);
    transition:
      background var(--t-touch) var(--ease),
      color var(--t-touch) var(--ease);
  }

  .new-tab:hover,
  .new-tab[aria-expanded="true"] {
    background: var(--raised);
    color: var(--text);
  }

  @media (pointer: coarse) {
    .new-tab { width: 44px; height: 44px; }
  }
</style>
