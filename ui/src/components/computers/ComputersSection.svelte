<script lang="ts">
  import { onMount } from "svelte";
  import { computers } from "../../lib/computers/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import AddComputer from "./AddComputer.svelte";
  import ComputerRow from "./ComputerRow.svelte";

  /** Leaves settings, so unsaved changes are asked about first. */
  let { onOpenFolders }: { onOpenFolders: (computer: string) => void } = $props();
  /** The row that takes focus as soon as it is on screen. */
  let added = $state("");

  onMount(() => {
    void computers.refresh();
  });
</script>

<section class="settings-section" aria-labelledby="settings-computers">
  <h2 id="settings-computers">{t("Computers")}</h2>
  <p class="st-section-description">{t("Work on your other computers from this window. The agent runs there, with the files and keys of that computer.")}</p>
  {#if computers.any}
    <div class="st-card">
      {#each computers.list as computer (computer.id)}
        <ComputerRow {computer} {onOpenFolders} focus={added === computer.id} onFocused={() => (added = "")} />
      {/each}
    </div>
  {/if}
  <AddComputer onAdded={(computer) => (added = computer.id)} />
</section>
