<script lang="ts">
  import type { Status } from "../../../lib/mcp/problems";
  import Icon from "../../Icon.svelte";

  let { status }: { status: Status } = $props();
</script>

<span class="mcp-status" class:is-warn={status.warn} aria-live="polite">
  {#if status.warn}<Icon name="info" size={13} />{/if}<span>{status.text}</span>
</span>
