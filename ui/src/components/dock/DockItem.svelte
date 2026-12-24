<script lang="ts">
  import type { Dock } from "../../lib/dock/dock.svelte";
  import { type ItemTab, parseAtlasKey, parseItem } from "../../lib/dock/surface-id";
  import AtlasTab from "./AtlasTab.svelte";
  import ChatTab from "./ChatTab.svelte";
  import FileTab from "./FileTab.svelte";
  import TerminalTab from "./TerminalTab.svelte";

  let { id, dock, visible }: { id: ItemTab; dock: Dock; visible: boolean } = $props();
  const item = $derived(parseItem(id));
</script>

{#if item?.kind === "file"}
  <FileTab path={item.key} {dock} {visible} />
{:else if item?.kind === "chat"}
  <ChatTab sessionId={item.key} {dock} {visible} />
{:else if item?.kind === "terminal"}
  <TerminalTab id={item.key} {dock} {visible} />
{:else if item?.kind === "atlas"}
  {@const page = parseAtlasKey(item.key)}
  <AtlasTab space={page.space} path={page.path} {dock} {visible} />
{/if}
