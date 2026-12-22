<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { overlayPresence } from "../lib/overlay-presence";
  import Icon from "./Icon.svelte";

  let { unread, reviewing, onJump }: { unread: number; reviewing: boolean; onJump: () => void } = $props();
  const label = $derived(
    unread > 0 ? t("Scroll down, new messages: {0}", [unread]) : t("Scroll to latest message"),
  );
</script>

<div class="jump-wrap inline-popover" transition:overlayPresence|global class:is-reviewing={reviewing}>
  <button class="jump" type="button" aria-label={label} onclick={onJump}>
    <span>{t("Scroll down")}</span>
    {#if unread > 0}
      <span class="jump-count" aria-hidden="true">{unread}</span>
    {/if}
    <Icon name="chevron-down" size={13} />
  </button>
</div>
