<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "../../lib/i18n.svelte";
  import { server } from "../../lib/server/store.svelte";
  import ServerConnect from "./ServerConnect.svelte";
  import ServerLinked from "./ServerLinked.svelte";

  onMount(() => {
    void server.refresh();
  });
</script>

<section class="settings-section" aria-labelledby="settings-server">
  <h2 id="settings-server">{t("Server")}</h2>
  {#if server.linked}<ServerLinked />{:else}<ServerConnect />{/if}
</section>

<style>
  .settings-section { gap: var(--space-4); }
</style>
