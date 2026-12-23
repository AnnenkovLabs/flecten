<script lang="ts">
  import type { Computer } from "../../../../shared/computers";
  import { t } from "../../lib/i18n.svelte";
  import { phone } from "../../lib/phone.svelte";
  import { browser } from "../../lib/remote/state.svelte";
  import AddByLink from "./AddByLink.svelte";
  import AddBySsh from "./AddBySsh.svelte";
  import "../settings/web-search-settings.css";

  let { onAdded }: { onAdded: (computer: Computer) => void } = $props();
  const id = $props.id();
  let way = $state<"link" | "ssh">("link");
  /** A phone only adds by link. */
  const linkOnly = $derived(browser && phone.current);
  const ways = $derived([
    { id: "link", label: t("With a link") },
    { id: "ssh", label: t("Over SSH") },
  ] as const);
</script>

<div class="st-group add" role="group" aria-labelledby={id}>
  <h3 class="st-group-title" {id}>{t("Add a computer")}</h3>
  {#if !linkOnly}
    <div>
      <div class="ws-segmented" role="group" aria-label={t("How to add it")}>
        {#each ways as option (option.id)}
          <button type="button" class="ws-seg-btn" class:is-on={way === option.id} aria-pressed={way === option.id} onclick={() => (way = option.id)}>{option.label}</button>
        {/each}
      </div>
    </div>
  {/if}
  {#if way === "link" || linkOnly}<AddByLink {onAdded} />{:else}<AddBySsh {onAdded} />{/if}
</div>

<style>
  .add { gap: var(--space-3); }
</style>
