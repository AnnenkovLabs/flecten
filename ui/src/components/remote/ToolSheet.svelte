<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { modal } from "../../lib/modal";
  import type { RunAction } from "../../lib/types";
  import Icon from "../Icon.svelte";
  import ToolDetail from "../ToolDetail.svelte";

  let { action, close, id }: { action: RunAction; close: () => void; id: string } = $props();
</script>
<dialog class="tool-sheet st-dialog" {id} use:modal aria-label={action.label}
  oncancel={event => { event.preventDefault(); close(); }}>
  <header><button aria-label={t("Back")} onclick={close}><Icon name="back" size={20} /></button>
    <span>{action.label}</span>
  </header>
  <div class="body"><ToolDetail {action} /></div>
</dialog>
<style>
  header { display:flex; align-items:center; gap:8px; min-height:52px; }
  button { display:grid; place-items:center; }
  .body { overflow:auto; padding:16px; }
</style>
