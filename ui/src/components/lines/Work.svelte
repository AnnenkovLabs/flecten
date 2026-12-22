<script lang="ts">
  import type { LinesLineState } from "../../../../shared/lines";
  import { useLines } from "../../lib/lines/store.svelte";
  import { work } from "../../lib/lines/work";
  import { t } from "../../lib/i18n.svelte";
  import Sheet from "./Sheet.svelte";
  import Threads from "./Threads.svelte";
  import Watches from "./Watches.svelte";

  let {item}:{item:LinesLineState}=$props();
  const lines=useLines();
  const list=$derived(work(item));
</script>
<Sheet title={t("Work")} close={()=>lines.panel=null}>
  {#if !list.rows.length && !item.watches.length}<p class="ln-meta">{t("Nothing open right now.")}</p>{/if}
  <Threads {item} {list}/>
  <Watches {item}/>
</Sheet>
