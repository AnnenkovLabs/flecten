<script lang="ts">
  import { useLines } from "../../lib/lines/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import Picture from "./Picture.svelte";
  import InboxRow from "./InboxRow.svelte";
  import "./lines.css";

  const lines=useLines();
  const items=$derived(lines.data?.inbox ?? []);
  const groups=$derived([...new Set(items.map(i=>i.lineId))]);
</script>

<section class="lines" aria-label={t("Inbox")}>
  <div class="ln-page ln-stack">
    <h1 class="ln-title">{t("Inbox")}</h1>
    {#if lines.error}<div class="ln-error" role="alert">{lines.error}</div>{/if}
    {#each groups as id (id)}
      {@const line=lines.find(id)?.line}
      {#if line}
        <section>
          <h2 class="ln-title ln-row"><Picture {line} size={24}/>{line.name}</h2>
          {#each items.filter(i=>i.lineId===id) as item (item.id)}
            <InboxRow {item}/>
          {/each}
        </section>
      {/if}
    {:else}
      <p class="ln-meta">{t("Nothing is waiting for you.")}</p>
    {/each}
  </div>
</section>
<style>
  .lines {overflow:auto;flex:1;min-height:0}
</style>
