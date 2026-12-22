<script lang="ts">
  import { useLines } from "../../lib/lines/store.svelte";
  import { t } from "../../lib/i18n.svelte";

  let {name,sessionId}:{name:string;sessionId:string}=$props();
  const lines=useLines();
</script>
<div class="lines"><div class="ln-row ln-meta">{t("Sent to {0}",[name])}<button class="ln-link" onclick={()=>lines.open(sessionId)}>{t("Open")}</button></div></div>
