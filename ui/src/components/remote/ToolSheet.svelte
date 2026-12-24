<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { modal } from "../../lib/modal";
  import { useChat } from "../../lib/run/chat-scope";
  import { cancelToolCall } from "../../lib/run/intents";
  import type { RunAction } from "../../lib/types";
  import Icon from "../Icon.svelte";
  import ToolDetail from "../ToolDetail.svelte";

  let { action, close, id }: { action: RunAction; close: () => void; id: string } = $props();
  const side = useChat();
</script>
<dialog class="tool-sheet st-dialog" {id} use:modal aria-label={action.label}
  oncancel={event => { event.preventDefault(); close(); }}>
  <header><button aria-label={t("Back")} onclick={close}><Icon name="back" size={20} /></button>
    <span>{action.label}</span>
    {#if action.running}<button class="st-btn st-btn--quiet stop" type="button" onclick={() => cancelToolCall(side?.id, action.id)}><Icon name="stop" size={14} />{t("Stop tool")}</button>{/if}
  </header>
  <div class="body"><ToolDetail {action} /></div>
</dialog>
<style>
  header { display:flex; align-items:center; gap:8px; min-height:52px; }
  header > button:first-child { display:grid; place-items:center; }
  .stop { margin-inline:auto 16px; }
  .body { overflow:auto; padding:16px; }
</style>
