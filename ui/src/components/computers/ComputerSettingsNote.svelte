<script lang="ts">
  import { computers } from "../../lib/computers/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import type { SettingsSectionId } from "../../lib/settings/sections";

  /** The open folder's computer, when the settings shown are its own. */
  let { section, location }: { section: SettingsSectionId; location?: string | undefined } = $props();

  /** These belong to this window, wherever the folder is. */
  const local: readonly SettingsSectionId[] = ["appearance", "themes", "remote", "computers"];
  const computer = $derived(local.includes(section) ? undefined : computers.find(location));
</script>

{#if computer}
  <p class="st-hint" role="status">
    {computer.status === "offline"
      ? t("{0} is offline, so its settings cannot be changed now.", [computer.name])
      : t("These are the settings of {0}.", [computer.name])}
  </p>
{/if}

<style>
  p { margin-block: 0; padding-top: 16px; }
</style>
