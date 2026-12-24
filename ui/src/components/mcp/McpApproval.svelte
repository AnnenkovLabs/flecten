<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import type { McpCall } from "../../lib/mcp/app-names";
  import { valueRow } from "../../lib/mcp/app-values";
  import McpValues from "./McpValues.svelte";

  let { call, args = [] }: { call: McpCall; args?: { name: string; value: string }[] | undefined } = $props();
  const rows = $derived(args.map((arg) => valueRow(arg.name, arg.value)));
  const readsOnly = $derived(call.view?.readOnly === true && call.view.destructive !== true);
</script>

{#if rows.length > 0}
  <div class="args"><McpValues {rows} clamp /></div>
{/if}
<p class="claim">
  {readsOnly ? t("The service says this only reads") : t("This can change data in {0}", [call.serverName])}
</p>

<style>
  .args {
    display: grid;
    margin-top: 10px;
  }

  .claim {
    margin: 8px 0 0;
    color: var(--text-2);
    font-size: 12.5px;
    line-height: 1.5;
  }
</style>
